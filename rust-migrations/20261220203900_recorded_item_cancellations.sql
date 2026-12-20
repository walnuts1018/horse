ALTER TABLE recorded_purchase_adjustments
    ADD COLUMN cancelled_item_id uuid,
    ADD CONSTRAINT recorded_purchase_adjustments_cancelled_item_fk
        FOREIGN KEY (household_id, purchase_id, cancelled_item_id)
        REFERENCES purchase_items(household_id, purchase_id, id);

CREATE UNIQUE INDEX recorded_purchase_adjustments_cancelled_item_idx
    ON recorded_purchase_adjustments(cancelled_item_id) WHERE cancelled_item_id IS NOT NULL;

CREATE VIEW active_purchase_items WITH (security_invoker = true) AS
SELECT i.* FROM purchase_items i
WHERE NOT EXISTS (
    SELECT 1 FROM recorded_purchase_adjustments a WHERE a.cancelled_item_id = i.id
);

CREATE OR REPLACE VIEW category_spending_facts WITH (security_invoker = true) AS
WITH eligible AS NOT MATERIALIZED (
    SELECT household_id, id, occurred_at, review_status = 'pending' AS pending
    FROM purchases
    WHERE (review_status = 'confirmed' AND status = 'POSTED')
       OR (review_status = 'pending' AND status IN ('DRAFT', 'POSTED'))
)
SELECT p.household_id, p.id AS purchase_id, p.occurred_at, p.pending, i.category_id, i.amount_yen
FROM eligible p
JOIN active_purchase_items i ON i.household_id = p.household_id AND i.purchase_id = p.id
UNION ALL
SELECT p.household_id, p.id, p.occurred_at, false, i.category_id, c.amount_delta_yen
FROM eligible p
JOIN purchase_corrections c ON c.household_id = p.household_id AND c.purchase_id = p.id
LEFT JOIN purchase_items i ON i.household_id = c.household_id AND i.purchase_id = c.purchase_id AND i.id = c.item_id
WHERE NOT p.pending
UNION ALL
SELECT p.household_id, p.id, p.occurred_at, false, category.id, a.amount_delta_yen
FROM eligible p
JOIN recorded_purchase_adjustments a ON a.household_id = p.household_id AND a.purchase_id = p.id
CROSS JOIN LATERAL (
    -- 訂正額は会計単位で保存され、品目別の内訳はないため、カテゴリを一意に決められないときは未分類に集計する。
    SELECT CASE WHEN count(*) = 1 THEN min(category_id::text)::uuid END AS id
    FROM (
        SELECT DISTINCT category_id FROM active_purchase_items i
        WHERE i.household_id = p.household_id AND i.purchase_id = p.id
    ) categories
) category
WHERE NOT p.pending AND a.cancelled_item_id IS NULL;
