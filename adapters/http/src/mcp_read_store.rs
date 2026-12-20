use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Date, Jsonb, Nullable, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::{AsyncPgConnection, PgPool};
use rmcp::ErrorData;
use serde_json::Value;
use uuid::Uuid;

use super::super::{HouseholdContext, read_contract::input_error};

#[derive(QueryableByName)]
struct ResultJson {
    #[diesel(sql_type = Jsonb)]
    payload: Value,
}

pub(super) async fn items(
    pool: &PgPool,
    household: &HouseholdContext,
    name: &str,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Value, ErrorData> {
    let mut conn = pool.get().await.map_err(query_error)?;
    let rows = sql_query(
        r"
        WITH items AS (
            SELECT i.*, p.occurred_at, p.merchant
            FROM purchase_items i
            JOIN purchases p ON p.household_id = i.household_id AND p.id = i.purchase_id
            WHERE i.household_id = $1 AND EXISTS (
                SELECT 1 FROM household_members hm
                WHERE hm.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
            )
              AND strpos(lower(i.name), lower($3)) > 0
              AND p.review_status NOT IN ('rejected', 'deleted')
        ), page AS (
            SELECT * FROM items
            WHERE $4 IS NULL OR (occurred_at, id) < (
                SELECT occurred_at, id FROM items WHERE id = $4
            )
            ORDER BY occurred_at DESC, id DESC
            LIMIT ($5 + 1)
        ), visible AS (
            SELECT * FROM page ORDER BY occurred_at DESC, id DESC LIMIT $5
        )
        SELECT jsonb_build_object(
            'valid_cursor', $4 IS NULL OR EXISTS (SELECT 1 FROM items WHERE id = $4),
            'has_next_page', (SELECT count(*) FROM page) > $5,
            'next_cursor', (SELECT id FROM visible ORDER BY occurred_at, id LIMIT 1),
            'items', COALESCE((SELECT jsonb_agg(
                jsonb_build_object(
                    'item_uuid', i.id, 'purchase_uuid', i.purchase_id, 'name', i.name,
                    'merchant', i.merchant, 'occurred_at', i.occurred_at, 'amount_yen', i.amount_yen,
                    'category_uuid', i.category_id, 'category_name', c.name,
                    'allocations', COALESCE(a.payload, '[]'::jsonb)
                ) ORDER BY i.occurred_at DESC, i.id DESC
            )
            FROM visible i
            LEFT JOIN categories c ON c.household_id = i.household_id AND c.id = i.category_id
            LEFT JOIN LATERAL (
                SELECT jsonb_agg(jsonb_build_object(
                    'pool_uuid', pa.pool_id, 'pool_name', pp.name, 'amount_yen', pa.amount_yen
                ) ORDER BY pa.pool_id) AS payload
                FROM purchase_allocations pa
                JOIN pools pp ON pp.household_id = pa.household_id AND pp.id = pa.pool_id
                WHERE pa.household_id = $1 AND pa.purchase_id = i.purchase_id AND pa.item_id = i.id
            ) a ON true), '[]'::jsonb)
        ) AS payload
        ",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(household.actor_id)
    .bind::<Text, _>(name)
    .bind::<Nullable<SqlUuid>, _>(after)
    .bind::<BigInt, _>(limit)
    .get_result::<ResultJson>(&mut conn)
    .await
    .map_err(query_error)?;
    let mut payload = rows.payload;
    if payload
        .as_object_mut()
        .and_then(|map| map.remove("valid_cursor"))
        != Some(Value::Bool(true))
    {
        return Err(input_error(
            "cursor",
            "invalid_cursor",
            "Use a cursor from the same item search.",
        ));
    }
    if payload["has_next_page"] != true {
        payload["next_cursor"] = Value::Null;
    }
    if let Some(items) = payload.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            add_purchase_id(item, "purchase_uuid");
        }
    }
    Ok(payload)
}

pub(super) async fn duplicates(
    pool: &PgPool,
    household: &HouseholdContext,
    date: chrono::NaiveDate,
    amount: i64,
    merchant: &str,
    limit: i64,
) -> Result<Value, ErrorData> {
    let mut conn = pool.get().await.map_err(query_error)?;
    duplicate_candidates(&mut conn, household, date, amount, merchant, limit).await
}

// 日付と金額の近さはスコアにしか使っておらず、全購入・全観測をスコアリングしていた。
// 明細の計上日は購入日から最大1か月程度ずれ、金額も手数料程度の差はあり得るため、
// その範囲を先にWHERE句で絞り、インデックスで候補を減らしてからスコアを計算する。
async fn duplicate_candidates(
    conn: &mut AsyncPgConnection,
    household: &HouseholdContext,
    date: chrono::NaiveDate,
    amount: i64,
    merchant: &str,
    limit: i64,
) -> Result<Value, ErrorData> {
    sql_query(
        r"
        WITH allowed AS (
            SELECT 1 FROM household_members
            WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL
        ), windows AS (
            SELECT ($3::date - 31)::timestamp AT TIME ZONE 'Asia/Tokyo' AS occurred_from,
                   ($3::date + 32)::timestamp AT TIME ZONE 'Asia/Tokyo' AS occurred_to,
                   GREATEST(1000::bigint, $4 / 10) AS amount_tolerance
        ), candidates AS (
            SELECT 'purchase'::text AS kind, p.id, p.occurred_at, p.merchant, p.review_status,
                   pa.amount_yen, NULL::uuid AS document_id, NULL::text AS source_reference
            FROM purchases p
            CROSS JOIN windows w
            LEFT JOIN LATERAL (
                SELECT sum(amount_yen) AS amount_yen
                FROM purchase_items
                WHERE household_id = $1 AND purchase_id = p.id
            ) pa ON true
            WHERE p.household_id = $1 AND EXISTS (SELECT 1 FROM allowed)
              AND p.occurred_at >= w.occurred_from AND p.occurred_at < w.occurred_to
              AND (pa.amount_yen IS NULL OR abs(pa.amount_yen - $4) <= w.amount_tolerance)
            UNION ALL
            SELECT 'observation', o.id, o.occurred_at, o.merchant, NULL, o.amount_yen, o.source_document_id, o.source_reference
            FROM source_observations o
            CROSS JOIN windows w
            WHERE o.household_id = $1 AND o.currency_code = 'JPY' AND EXISTS (SELECT 1 FROM allowed)
              AND (o.occurred_at IS NULL
                   OR (o.occurred_at >= w.occurred_from AND o.occurred_at < w.occurred_to))
              AND (o.amount_yen IS NULL OR abs(o.amount_yen - $4) <= w.amount_tolerance)
        ), compared AS (
            SELECT candidates.*, (occurred_at AT TIME ZONE 'Asia/Tokyo')::date - $3 AS date_difference_days,
                   amount_yen - $4 AS amount_difference_yen,
                   CASE
                       WHEN normalized.candidate = '' THEN NULL
                       WHEN normalized.candidate = normalized.requested THEN 1.0
                       WHEN strpos(normalized.candidate, normalized.requested) > 0
                         OR strpos(normalized.requested, normalized.candidate) > 0
                         THEN 0.5
                       ELSE 0.0
                   END AS merchant_similarity
            FROM candidates
            CROSS JOIN LATERAL (
                SELECT lower(regexp_replace(trim(candidates.merchant), '\s+', ' ', 'g')) AS candidate,
                       lower(regexp_replace(trim($5), '\s+', ' ', 'g')) AS requested
            ) normalized
        ), ranked AS (
            SELECT compared.*,
                   COALESCE(merchant_similarity, 0)
                     + COALESCE(1.0 / (1 + abs(date_difference_days::numeric)), 0)
                     + COALESCE(1.0 / (1 + abs(amount_difference_yen) / 100), 0) AS score
            FROM compared
            ORDER BY score DESC, kind, id LIMIT $6
        )
        SELECT COALESCE(jsonb_agg(
            jsonb_build_object(
                'kind', r.kind, 'uuid', r.id, 'occurred_at', r.occurred_at, 'merchant', r.merchant,
                'amount_yen', r.amount_yen, 'review_status', r.review_status, 'document_uuid', r.document_id,
                'source_reference', r.source_reference, 'date_difference_days', r.date_difference_days,
                'amount_difference_yen', r.amount_difference_yen, 'merchant_similarity', r.merchant_similarity,
                'item_count', COALESCE(i.count, 0), 'items', COALESCE(i.payload, '[]'::jsonb),
                'evidence_count', COALESCE(e.count, 0), 'evidence', COALESCE(e.payload, '[]'::jsonb)
            ) ORDER BY r.score DESC, r.kind, r.id
        ), '[]'::jsonb) AS payload
        FROM ranked r
        LEFT JOIN LATERAL (
            SELECT max(total_count) AS count, jsonb_agg(to_jsonb(i) - 'total_count' ORDER BY i.id) AS payload
            FROM (
                SELECT id, name, amount_yen, count(*) OVER () AS total_count
                FROM purchase_items WHERE r.kind = 'purchase' AND household_id = $1 AND purchase_id = r.id
                ORDER BY id LIMIT 50
            ) i
        ) i ON true
        LEFT JOIN LATERAL (
            SELECT max(total_count) AS count, jsonb_agg(to_jsonb(e) - 'total_count'
                ORDER BY e.document_uuid, e.source_reference, e.link_kind, e.item_uuid) AS payload
            FROM (
                SELECT *, count(*) OVER () AS total_count FROM (
                    SELECT e.source_document_id AS document_uuid, e.source_reference,
                           e.observation_id AS observation_uuid, e.purchase_id AS purchase_uuid,
                           e.item_id AS item_uuid, 'evidence'::text AS link_kind, sd.source_kind,
                           o.merchant AS observation_merchant, o.occurred_at AS observation_occurred_at,
                           o.amount_yen AS observation_amount_yen
                    FROM evidence_links e
                    JOIN source_documents sd ON sd.household_id = e.household_id AND sd.id = e.source_document_id
                    LEFT JOIN source_observations o ON o.household_id = e.household_id AND o.id = e.observation_id
                    WHERE e.household_id = $1 AND (
                        (r.kind = 'purchase' AND e.purchase_id = r.id) OR
                        (r.kind = 'observation' AND e.observation_id = r.id)
                    )
                    UNION ALL
                    SELECT c.source_document_id, c.source_reference, c.observation_id, c.purchase_id, NULL,
                           'confirmed_match', sd.source_kind, o.merchant, o.occurred_at, o.amount_yen
                    FROM source_confirmations c
                    JOIN source_documents sd ON sd.household_id = c.household_id AND sd.id = c.source_document_id
                    LEFT JOIN source_observations o ON o.household_id = c.household_id AND o.id = c.observation_id
                    WHERE c.household_id = $1 AND c.status = 'confirmed' AND (
                        (r.kind = 'purchase' AND c.purchase_id = r.id) OR
                        (r.kind = 'observation' AND c.source_document_id = r.document_id AND c.source_reference = r.source_reference)
                    )
                ) links ORDER BY document_uuid, source_reference, link_kind, item_uuid LIMIT 50
            ) e
        ) e ON true
        ",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(household.actor_id)
    .bind::<Date, _>(date)
    .bind::<BigInt, _>(amount)
    .bind::<Text, _>(merchant)
    .bind::<BigInt, _>(limit)
    .get_result::<ResultJson>(conn)
    .await
    .map(|row| {
        let mut candidates = row.payload;
        if let Some(rows) = candidates.as_array_mut() {
            for row in rows {
                if row.get("kind").and_then(Value::as_str) == Some("purchase") {
                    add_purchase_id(row, "uuid");
                }
                if let Some(evidence) = row.get_mut("evidence").and_then(Value::as_array_mut) {
                    for link in evidence {
                        add_purchase_id(link, "purchase_uuid");
                    }
                }
            }
        }
        serde_json::json!({ "candidates": candidates })
    })
    .map_err(query_error)
}

fn add_purchase_id(row: &mut Value, uuid_field: &str) {
    if let Some(id) = row
        .get(uuid_field)
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
    {
        row["purchase_id"] = Value::String(encode(NodeKind::Purchase, id).to_string());
    }
}

fn query_error(error: impl std::fmt::Display) -> ErrorData {
    tracing::warn!(%error, "MCP household query failed");
    ErrorData::internal_error("The requested data could not be loaded.", None)
}

fn encode_member_fields(row: &mut Value, fields: &[&str]) {
    for field in fields {
        if let Some(value) = row.get_mut(*field)
            && let Some(id) = value.as_str().and_then(|uuid| Uuid::parse_str(uuid).ok())
        {
            *value = Value::String(encode(NodeKind::Member, id).to_string());
        }
    }
}

fn encode_member_rows(rows: Option<&mut Value>, fields: &[&str]) {
    if let Some(rows) = rows.and_then(Value::as_array_mut) {
        for row in rows {
            encode_member_fields(row, fields);
        }
    }
}

fn encode_settings_member_ids(settings: &mut Value) {
    if let Some(defaults) = settings.get_mut("burden_defaults") {
        encode_member_rows(defaults.pointer_mut("/effective/weights"), &["member_id"]);
        if let Some(history) = defaults.get_mut("history").and_then(Value::as_array_mut) {
            for revision in history {
                encode_member_rows(revision.get_mut("weights"), &["member_id"]);
            }
        }
    }
    encode_member_rows(
        settings.get_mut("payment_hints"),
        &["member_id", "used_by_member_id"],
    );
}

pub(super) async fn context_settings(
    pool: &PgPool,
    household: &HouseholdContext,
) -> Result<Value, ErrorData> {
    let mut conn = pool.get().await.map_err(query_error)?;
    let mut result = sql_query(
        r"
        WITH allowed AS (
            SELECT hm.role, h.name, h.revision::text AS revision
            FROM household_members hm JOIN households h ON h.id = hm.household_id
            WHERE hm.household_id = $1 AND hm.member_id = $2 AND hm.left_at IS NULL
        ), histories AS (
            SELECT effective_from, version, retired,
                   jsonb_agg(jsonb_build_object('member_id', member_id, 'weight', weight)
                             ORDER BY member_id) AS weights
            FROM household_member_allocation_default_history
            WHERE household_id = $1 AND EXISTS (SELECT 1 FROM allowed)
            GROUP BY effective_from, version, retired
        )
        SELECT jsonb_build_object(
            'viewer_role', (SELECT role FROM allowed),
            'household_name', (SELECT name FROM allowed),
            'household_revision', (SELECT revision FROM allowed),
            'burden_defaults', jsonb_build_object(
                'effective', (SELECT to_jsonb(h) - 'retired' FROM histories h
                    WHERE NOT h.retired AND h.effective_from <= (CURRENT_TIMESTAMP AT TIME ZONE 'Asia/Tokyo')::date
                    ORDER BY h.effective_from DESC, h.version DESC LIMIT 1),
                'history', COALESCE((SELECT jsonb_agg(
                    CASE WHEN h.retired THEN to_jsonb(h) ELSE to_jsonb(h) - 'retired' END
                    ORDER BY effective_from, version) FROM histories h), '[]'::jsonb)
            ),
            'payment_hints', COALESCE((
                SELECT jsonb_agg(
                    jsonb_build_object('id', id, 'label', label, 'payer_kind', kind,
                                       'member_id', member_id, 'used_by_member_id', used_by_member_id)
                    ORDER BY lower(label), id
                ) FROM payment_identifiers
                WHERE household_id = $1 AND EXISTS (SELECT 1 FROM allowed)
            ), '[]'::jsonb)
        ) AS payload
        ",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(household.actor_id)
    .get_result::<ResultJson>(&mut conn)
    .await
    .map_err(query_error)?;
    encode_settings_member_ids(&mut result.payload);
    Ok(result.payload)
}

pub(super) async fn purchase_context(
    pool: &PgPool,
    household: &HouseholdContext,
    purchases: &[Uuid],
) -> Result<Value, ErrorData> {
    let mut conn = pool.get().await.map_err(query_error)?;
    let mut result = sql_query(
        r"
        SELECT COALESCE(jsonb_object_agg(p.id, jsonb_build_object(
            'registered_by', jsonb_build_object(
                'member_id', p.created_by, 'display_name', registered.display_name,
                'origin', p.created_by_kind, 'agent_display_name', evidence.agent_display_name
            ),
            'confirmed_by', CASE WHEN p.confirmed_by_member_id IS NOT NULL THEN
                jsonb_build_object('member_id', p.confirmed_by_member_id,
                                   'display_name', reviewer.display_name, 'at', p.confirmed_at)
                ELSE NULL END,
            'latest_mcp_review', review.audit,
            'correction_proposals', COALESCE(proposals.rows, '[]'::jsonb),
            'timestamp_corrections', COALESCE(timestamps.rows, '[]'::jsonb),
            'evidence', COALESCE(evidence.rows, '[]'::jsonb)
        )), '{}'::jsonb) AS payload
        FROM purchases p
        JOIN members registered ON registered.id = p.created_by
        LEFT JOIN members reviewer ON reviewer.id = p.confirmed_by_member_id
        LEFT JOIN LATERAL (
            SELECT jsonb_agg(jsonb_build_object(
                'document_id', e.source_document_id, 'source_reference', e.source_reference,
                'source_kind', d.source_kind, 'filename', d.original_filename,
                'title', COALESCE(d.metadata->>'evidenceTitle', d.original_filename),
                'rationale', e.observation->>'rationale', 'confidence', e.observation->>'confidence',
                'memo', CASE WHEN memo.document_id IS NOT NULL THEN jsonb_build_object(
                    'text', memo.text, 'revision', memo.revision, 'maxLength', memo.max_length,
                    'editable', memo.kind = 'text' OR memo.created_by = $2
                ) ELSE NULL END
            ) ORDER BY e.created_at DESC, e.id) AS rows,
                (array_agg(e.observation->>'agentDisplayName' ORDER BY e.created_at, e.id)
                    FILTER (WHERE e.observation->>'agentDisplayName' IS NOT NULL))[1] AS agent_display_name
            FROM evidence_links e
            JOIN source_documents d ON d.household_id = e.household_id AND d.id = e.source_document_id
            LEFT JOIN source_document_memos memo ON memo.household_id = d.household_id AND memo.document_id = d.id
            WHERE e.household_id = p.household_id AND e.purchase_id = p.id
        ) evidence ON true
        LEFT JOIN LATERAL (
            SELECT jsonb_build_object(
                'id', a.id, 'action', a.action, 'actor_member_id', a.actor_id,
                'actor_name', m.display_name, 'at', a.acted_at,
                'agent_display_name', a.agent_display_name
            ) AS audit
            FROM mcp_purchase_review_actions a
            JOIN members m ON m.id = a.actor_id
            WHERE a.household_id = p.household_id
              AND a.purchase_rows @> jsonb_build_array(jsonb_build_object('purchase_id', p.id))
            ORDER BY a.acted_at DESC, a.id DESC LIMIT 1
        ) review ON true
        LEFT JOIN LATERAL (
            SELECT jsonb_agg(to_jsonb(proposal) ORDER BY proposal.created_at DESC, proposal.id DESC) AS rows
            FROM (
                SELECT q.id, q.proposed_by, m.display_name AS actor_name, q.created_at, q.base_revision,
                       q.reason, q.previous, q.proposed,
                       CASE WHEN q.approval IS NOT NULL THEN 'applied'
                            WHEN q.superseded_by IS NOT NULL THEN 'superseded'
                            WHEN q.base_revision <> p.revision THEN 'stale' ELSE 'pending' END AS status,
                       q.superseded_by,
                       (q.approval IS NULL AND q.superseded_by IS NULL AND q.base_revision <> p.revision) AS stale
                FROM mcp_purchase_correction_proposals q
                JOIN members m ON m.id = q.proposed_by
                WHERE q.household_id = p.household_id AND q.purchase_id = p.id
                  AND (q.approval IS NOT NULL OR NOT (q.proposed ? 'webPatch'))
                ORDER BY q.created_at DESC, q.id DESC LIMIT 10
            ) proposal
        ) proposals ON true
        LEFT JOIN LATERAL (
            SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.revision DESC) AS rows
            FROM (
                SELECT c.base_revision + 1 AS revision, c.member_id,
                       c.before_occurred_at, c.before_date_precision, c.occurred_at, c.changed_at
                FROM purchase_timestamp_corrections c
                WHERE c.household_id = p.household_id AND c.purchase_id = p.id
                ORDER BY c.base_revision DESC LIMIT 10
            ) operation
        ) timestamps ON true
        WHERE p.household_id = $1 AND p.id = ANY($3)
          AND EXISTS (
              SELECT 1 FROM household_members
              WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL
          )
        ",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(household.actor_id)
    .bind::<diesel::sql_types::Array<SqlUuid>, _>(purchases)
    .get_result::<ResultJson>(&mut conn)
    .await
    .map_err(query_error)?;
    if let Some(purchases) = result.payload.as_object_mut() {
        for purchase in purchases.values_mut() {
            encode_member_fields(&mut purchase["registered_by"], &["member_id"]);
            encode_member_fields(&mut purchase["confirmed_by"], &["member_id"]);
            encode_member_fields(&mut purchase["latest_mcp_review"], &["actor_member_id"]);
            if let Some(changes) = purchase
                .get_mut("timestamp_corrections")
                .and_then(Value::as_array_mut)
            {
                for change in changes {
                    encode_member_fields(change, &["member_id"]);
                }
            }
            if let Some(proposals) = purchase
                .get_mut("correction_proposals")
                .and_then(Value::as_array_mut)
            {
                for proposal in proposals {
                    encode_member_fields(proposal, &["proposed_by"]);
                    if let Some(payer) = proposal.pointer_mut("/previous/payer") {
                        encode_member_fields(payer, &["member_id"]);
                    }
                    if let Some(items) = proposal
                        .pointer_mut("/previous/items")
                        .and_then(Value::as_array_mut)
                    {
                        for item in items {
                            encode_member_rows(item.get_mut("member_allocations"), &["member_id"]);
                        }
                    }
                }
            }
        }
    }
    Ok(result.payload)
}

#[cfg(test)]
mod tests {
    use super::super::pending_review_reads::{PendingFilters, PendingReason, list_pending};
    use super::*;
    use diesel_async::SimpleAsyncConnection;
    use serde_json::json;

    #[test]
    fn settings_member_references_match_the_member_list_without_changing_hint_ids() {
        let member = Uuid::from_u128(2);
        let used_by = Uuid::from_u128(3);
        let opaque_member = encode(NodeKind::Member, member).to_string();
        let opaque_used_by = encode(NodeKind::Member, used_by).to_string();
        let mut settings = json!({
            "burden_defaults": {
                "effective": {"weights": [{"member_id": member, "weight": 2}]},
                "history": [{"weights": [{"member_id": member, "weight": 1}]}]
            },
            "payment_hints": [
                {"id": member, "member_id": member, "used_by_member_id": used_by},
                {"id": used_by, "member_id": null, "used_by_member_id": null}
            ]
        });

        encode_settings_member_ids(&mut settings);
        assert_eq!(
            settings["burden_defaults"]["effective"]["weights"][0]["member_id"],
            opaque_member
        );
        assert_eq!(
            settings["burden_defaults"]["history"][0]["weights"][0]["member_id"],
            opaque_member
        );
        assert_eq!(settings["payment_hints"][0]["id"], member.to_string());
        assert_eq!(settings["payment_hints"][0]["member_id"], opaque_member);
        assert_eq!(
            settings["payment_hints"][0]["used_by_member_id"],
            opaque_used_by
        );
        assert!(settings["payment_hints"][1]["member_id"].is_null());
    }

    #[tokio::test]
    async fn item_search_and_pending_review_use_purchase_status() {
        let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(postgres.connection_url())
            .await
            .unwrap();
        pool.get()
            .await
            .unwrap()
            .batch_execute(
                "INSERT INTO households (id, name) VALUES
                    ('00000000-0000-0000-0000-000000000001', 'Fixture');
                 INSERT INTO members (id, oidc_subject, display_name) VALUES
                    ('00000000-0000-0000-0000-000000000002', 'fixture-member', 'Member'),
                    ('00000000-0000-0000-0000-000000000003', 'fixture-outsider', 'Outsider');
                 INSERT INTO household_members (household_id, member_id, role) VALUES
                    ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER');
                 INSERT INTO purchases (id, household_id, occurred_at, merchant, created_by, review_status, allocation_rule_version)
                    SELECT uuid, '00000000-0000-0000-0000-000000000001', now(),
                           'Fixture shop', '00000000-0000-0000-0000-000000000002', status, 0
                    FROM (VALUES
                        ('00000000-0000-0000-0000-000000000051'::uuid, 'pending'),
                        ('00000000-0000-0000-0000-000000000052'::uuid, 'rejected')
                    ) AS purchase(uuid, status);
                 INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen) VALUES
                    ('00000000-0000-0000-0000-000000000061', '00000000-0000-0000-0000-000000000001',
                     '00000000-0000-0000-0000-000000000051', 'Fixture first', 100),
                    ('00000000-0000-0000-0000-000000000062', '00000000-0000-0000-0000-000000000001',
                     '00000000-0000-0000-0000-000000000051', 'Fixture second', 200),
                    ('00000000-0000-0000-0000-000000000063', '00000000-0000-0000-0000-000000000001',
                     '00000000-0000-0000-0000-000000000052', 'Fixture rejected', 400);",
            )
            .await
            .unwrap();

        let mut household = HouseholdContext {
            household_id: Uuid::from_u128(1),
            actor_id: Uuid::from_u128(2),
            name: "Fixture".into(),
        };
        let search = items(&pool, &household, "fixture", None, 50).await.unwrap();
        let names: Vec<_> = search["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Fixture second", "Fixture first"]);

        let pending_reviews = list_pending(&pool, &household, PendingFilters::default(), 10, None)
            .await
            .unwrap();
        assert_eq!(pending_reviews["count"], 1);
        assert_eq!(pending_reviews["total_yen"], 300);
        assert_eq!(
            pending_reviews["purchases"][0]["purchase_id"],
            encode(NodeKind::Purchase, Uuid::from_u128(0x51)).to_string()
        );
        assert_eq!(pending_reviews["purchases"][0]["merchant"], "Fixture shop");
        assert_eq!(pending_reviews["purchases"][0]["reason"], "unknown_payer");
        assert_eq!(pending_reviews["purchases"][0]["has_missing_burden"], true);
        assert_eq!(pending_reviews["missing_burden_count"], 1);
        assert_eq!(pending_reviews["purchases"][0]["item_count"], 2);
        assert_eq!(
            pending_reviews["purchases"][0]["uncategorized_item_count"],
            2
        );
        for (reason, expected) in [
            (PendingReason::UncategorizedItems, 1),
            (PendingReason::NoItems, 0),
            (PendingReason::MissingBurden, 1),
        ] {
            let filtered = list_pending(
                &pool,
                &household,
                PendingFilters {
                    reason: Some(reason),
                    ..PendingFilters::default()
                },
                10,
                None,
            )
            .await
            .unwrap();
            assert_eq!(filtered["count"], expected);
        }

        household.actor_id = Uuid::from_u128(3);
        assert!(
            list_pending(&pool, &household, PendingFilters::default(), 10, None)
                .await
                .is_err()
        );
        assert_eq!(
            items(&pool, &household, "fixture", None, 50).await.unwrap()["items"],
            json!([])
        );
    }
}
