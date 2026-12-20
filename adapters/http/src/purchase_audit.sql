WITH authorized AS (
    SELECT 1 FROM household_members
    WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL
), purchases_in_range AS (
    SELECT p.household_id, p.id, p.review_status, p.occurred_at,
           COALESCE(payer.kind, 'LEGACY') AS payer_kind,
           to_char(p.occurred_at AT TIME ZONE 'Asia/Tokyo', 'YYYY-MM') AS month
    FROM purchases p
    CROSS JOIN authorized
    LEFT JOIN purchase_payers payer
      ON payer.household_id = p.household_id AND payer.purchase_id = p.id
    WHERE p.household_id = $1
      AND p.occurred_at >= ($3::date::timestamp AT TIME ZONE 'Asia/Tokyo')
      AND p.occurred_at < (($4::date + 1)::timestamp AT TIME ZONE 'Asia/Tokyo')
      AND ((p.review_status = 'confirmed' AND p.status = 'POSTED')
        OR (p.review_status = 'pending' AND p.status IN ('DRAFT', 'POSTED')))
      AND ($5::boolean OR p.review_status = 'confirmed')
      AND (EXISTS (SELECT 1 FROM active_purchase_items i WHERE i.purchase_id = p.id)
        OR NOT EXISTS (SELECT 1 FROM recorded_purchase_adjustments a
                       WHERE a.purchase_id = p.id AND a.cancelled_item_id IS NOT NULL))
), items AS (
    SELECT i.household_id, i.id, i.purchase_id, i.category_id, i.amount_yen
    FROM purchases_in_range p JOIN active_purchase_items i ON i.household_id = p.household_id AND i.purchase_id = p.id
), spending AS (
    SELECT p.id AS purchase_id, f.category_id, f.amount_yen
    FROM purchases_in_range p JOIN category_spending_facts f
      ON f.household_id = p.household_id AND f.purchase_id = p.id
     AND f.occurred_at = p.occurred_at
    WHERE f.household_id = $1
      AND f.occurred_at >= ($3::date::timestamp AT TIME ZONE 'Asia/Tokyo')
      AND f.occurred_at < (($4::date + 1)::timestamp AT TIME ZONE 'Asia/Tokyo')
), item_totals AS (
    SELECT purchase_id, count(*) AS item_count, sum(amount_yen)::bigint AS item_amount_yen
    FROM items GROUP BY purchase_id
), spending_totals AS (
    SELECT purchase_id, sum(amount_yen)::bigint AS amount_yen
    FROM spending GROUP BY purchase_id
), purchase_totals AS (
    SELECT p.id, p.month, p.review_status, p.payer_kind,
           coalesce(i.item_count, 0) AS item_count,
           coalesce(i.item_amount_yen, 0) AS item_amount_yen,
           coalesce(s.amount_yen, 0) AS amount_yen
    FROM purchases_in_range p
    LEFT JOIN item_totals i ON i.purchase_id = p.id
    LEFT JOIN spending_totals s ON s.purchase_id = p.id
), dimensions(dimension, bucket, purchase_count, item_count, amount_yen) AS (
    SELECT CASE WHEN GROUPING(month) = 0 THEN 'month'
                WHEN GROUPING(review_status) = 0 THEN 'status'
                ELSE 'payer' END,
           coalesce(month, review_status, lower(payer_kind)), count(*),
           coalesce(sum(item_count), 0)::bigint, coalesce(sum(amount_yen), 0)::bigint
    FROM purchase_totals GROUP BY GROUPING SETS ((month), (review_status), (payer_kind))
), categories_rollup AS (
    SELECT s.category_id, c.name AS category_name,
           sum(s.item_count)::bigint AS item_count,
           sum(s.amount_yen)::bigint AS amount_yen
    FROM (
        SELECT category_id, 0 AS item_count, amount_yen FROM spending
        UNION ALL SELECT category_id, 1, 0 FROM items
    ) s
    LEFT JOIN categories c ON c.household_id = $1 AND c.id = s.category_id
    GROUP BY s.category_id, c.name
    ORDER BY s.category_id NULLS LAST
    LIMIT 513
), current_item_burdens AS (
    SELECT a.item_id, a.member_id, a.amount_yen
    FROM items i JOIN purchase_item_member_allocations a
      ON a.household_id = i.household_id AND a.purchase_id = i.purchase_id AND a.item_id = i.id
), item_burdens AS (
    SELECT item_id, member_id, amount_yen FROM current_item_burdens
    UNION ALL
    SELECT a.item_id, a.member_id, a.amount_yen
    FROM items i JOIN purchase_member_burdens a
      ON a.household_id = i.household_id AND a.purchase_id = i.purchase_id AND a.item_id = i.id
    WHERE NOT EXISTS (SELECT 1 FROM current_item_burdens saved WHERE saved.item_id = i.id)
), member_amounts AS (
    SELECT member_id, amount_yen FROM item_burdens
    UNION ALL
    SELECT b.member_id, b.amount_delta_yen
    FROM purchases_in_range p JOIN purchase_corrections a ON a.household_id = p.household_id AND a.purchase_id = p.id
    JOIN correction_member_burdens b ON b.household_id = a.household_id AND b.correction_id = a.id
    WHERE p.review_status = 'confirmed'
    UNION ALL
    SELECT b.member_id, b.amount_delta_yen
    FROM purchases_in_range p JOIN recorded_purchase_adjustments a ON a.household_id = p.household_id AND a.purchase_id = p.id
    JOIN recorded_purchase_adjustment_member_deltas b ON b.household_id = a.household_id AND b.adjustment_id = a.id
    WHERE p.review_status = 'confirmed' AND a.cancelled_item_id IS NULL
), members_rollup AS (
    SELECT a.member_id, coalesce(hm.display_name_override, m.display_name) AS member_name,
           sum(a.amount_yen)::bigint AS amount_yen
    FROM member_amounts a
    JOIN household_members hm ON hm.household_id = $1 AND hm.member_id = a.member_id
    JOIN members m ON m.id = hm.member_id
    GROUP BY a.member_id, hm.display_name_override, m.display_name
    ORDER BY a.member_id
    LIMIT 129
), totals AS (
    SELECT count(*) AS purchase_count,
           coalesce(sum(item_count), 0)::bigint AS item_count,
           coalesce(sum(amount_yen), 0)::bigint AS amount_yen,
           (coalesce(sum(amount_yen), 0) - coalesce(sum(item_amount_yen), 0))::bigint AS adjustment_yen
    FROM purchase_totals
), discounts AS (
    SELECT count(*) AS item_count, coalesce(sum(amount_yen), 0)::bigint AS amount_yen
    FROM items WHERE amount_yen < 0
)
SELECT jsonb_build_object(
    'totals', (SELECT to_jsonb(totals) FROM totals),
    'negative_items', (SELECT to_jsonb(discounts) FROM discounts),
    'by_month', coalesce((SELECT jsonb_agg((to_jsonb(d) - 'dimension' - 'bucket') || jsonb_build_object('month', bucket) ORDER BY bucket) FROM dimensions d WHERE dimension = 'month'), '[]'::jsonb),
    'by_review_status', coalesce((SELECT jsonb_agg((to_jsonb(d) - 'dimension' - 'bucket') || jsonb_build_object('review_status', bucket) ORDER BY bucket) FROM dimensions d WHERE dimension = 'status'), '[]'::jsonb),
    'by_recorded_payer_kind', coalesce((SELECT jsonb_agg((to_jsonb(d) - 'dimension' - 'bucket') || jsonb_build_object('payer_kind', bucket) ORDER BY bucket) FROM dimensions d WHERE dimension = 'payer'), '[]'::jsonb),
    'by_category', coalesce((SELECT jsonb_agg(to_jsonb(c) ORDER BY category_id NULLS LAST) FROM categories_rollup c), '[]'::jsonb),
    'burden_by_member', coalesce((SELECT jsonb_agg(to_jsonb(m) ORDER BY member_id) FROM members_rollup m), '[]'::jsonb)
) AS payload FROM authorized
