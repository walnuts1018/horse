use bookkeeping_application::actual_settlement::{
    ActualSettlement, Payer, PurchaseExpense, calculate_actual_settlement,
};
use chrono::{DateTime, Utc};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Bool, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncPgConnection, RunQueryDsl};
use serde_json::Value;
use uuid::Uuid;

use crate::settlement_query::SettlementQueryPersistenceError;

#[derive(Default)]
pub struct PendingFilters<'a> {
    pub merchant: Option<&'a str>,
    pub source_kind: Option<&'a str>,
    pub reason: Option<&'a str>,
    pub minimum_amount_yen: Option<i64>,
    pub maximum_amount_yen: Option<i64>,
}

#[derive(QueryableByName)]
pub struct PendingRow {
    #[diesel(sql_type = SqlUuid)]
    pub purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    pub revision: i64,
    #[diesel(sql_type = Text)]
    pub merchant: String,
    #[diesel(sql_type = Timestamptz)]
    pub occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    pub payer_kind: String,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    pub payer_member_id: Option<Uuid>,
    #[diesel(sql_type = BigInt)]
    pub amount_yen: i64,
    #[diesel(sql_type = BigInt)]
    pub item_count: i64,
    #[diesel(sql_type = BigInt)]
    pub uncategorized_item_count: i64,
    #[diesel(sql_type = Bool)]
    pub has_missing_burden: bool,
    #[diesel(sql_type = Jsonb)]
    pub burdens: Value,
    #[diesel(sql_type = Jsonb)]
    legacy_payments: Value,
    #[diesel(sql_type = Jsonb)]
    pub sources: Value,
    #[diesel(sql_type = Text)]
    pub reason: String,
}

pub async fn pending_rows(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    filters: &PendingFilters<'_>,
    as_of: Option<DateTime<Utc>>,
) -> Result<Vec<PendingRow>, diesel::result::Error> {
    sql_query(
        r"
        WITH candidate AS (
            SELECT p.id, p.revision, p.merchant, p.occurred_at, p.status,
                   payer.kind, payer.member_id,
                   COALESCE(t.amount, 0) AS amount_yen, t.item_count, t.uncategorized_item_count
            FROM purchases p
            LEFT JOIN purchase_payers payer
              ON payer.household_id = p.household_id AND payer.purchase_id = p.id
            LEFT JOIN LATERAL (
                SELECT sum(i.amount_yen)::bigint AS amount, count(*) AS item_count,
                       count(*) FILTER (WHERE i.category_id IS NULL) AS uncategorized_item_count
                FROM purchase_items i WHERE i.household_id = p.household_id AND i.purchase_id = p.id
            ) t ON true
            WHERE p.household_id = $1 AND p.review_status = 'pending'
              AND ($2 IS NULL OR strpos(lower(p.merchant), lower($2)) > 0)
              AND ($3 IS NULL OR COALESCE(t.amount, 0) >= $3)
              AND ($4 IS NULL OR COALESCE(t.amount, 0) <= $4)
              AND ($5 IS NULL OR p.occurred_at < $5)
        ), review AS (
            SELECT p.id AS purchase_id, p.revision, p.merchant, p.occurred_at,
                   COALESCE(p.kind, 'LEGACY') AS payer_kind, p.member_id AS payer_member_id,
                   p.amount_yen, p.item_count, p.uncategorized_item_count, COALESCE(b.burdens, '[]'::jsonb) AS burdens,
                   COALESCE(l.payments, '[]'::jsonb) AS legacy_payments,
                   COALESCE(e.sources, '[]'::jsonb) AS sources, allocation_check.has_missing_burden,
                   CASE
                       WHEN p.kind = 'UNKNOWN' OR (
                           p.kind IS NULL AND (
                               p.status <> 'POSTED' OR l.payment_total IS DISTINCT FROM p.amount_yen
                               OR coalesce(l.all_payers_known, false) IS FALSE
                           )
                       ) THEN 'unknown_payer'
                       WHEN p.item_count = 0 OR allocation_check.has_missing_burden THEN 'missing_burden'
                       ELSE 'needs_review'
                   END AS reason
            FROM candidate p
            LEFT JOIN LATERAL (
                SELECT jsonb_agg(jsonb_build_array(a.member_id, a.amount_yen) ORDER BY a.member_id) AS burdens
                FROM (
                    SELECT member_id, sum(amount_yen)::bigint AS amount_yen
                    FROM (
                        SELECT member_id, amount_yen FROM purchase_item_member_allocations
                        WHERE household_id = $1 AND purchase_id = p.id
                        UNION ALL
                        SELECT legacy.member_id, legacy.amount_yen FROM purchase_member_burdens legacy
                        WHERE legacy.household_id = $1 AND legacy.purchase_id = p.id
                          AND NOT EXISTS (
                              SELECT FROM purchase_item_member_allocations current
                              WHERE current.household_id = $1 AND current.purchase_id = p.id
                                AND current.item_id = legacy.item_id
                          )
                    ) allocated
                    GROUP BY member_id
                ) a
            ) b ON true
            CROSS JOIN LATERAL (
                SELECT EXISTS (
                    SELECT 1 FROM purchase_items i
                    WHERE i.household_id = $1 AND i.purchase_id = p.id
                      AND i.amount_yen IS DISTINCT FROM coalesce(
                          (SELECT sum(a.amount_yen) FROM purchase_item_member_allocations a
                           WHERE a.household_id = $1 AND a.purchase_id = p.id AND a.item_id = i.id),
                          CASE WHEN p.kind IS NULL THEN
                              (SELECT sum(a.amount_yen) FROM purchase_member_burdens a
                               WHERE a.household_id = $1 AND a.purchase_id = p.id AND a.item_id = i.id)
                          END
                      )
                ) AS has_missing_burden
            ) allocation_check
            LEFT JOIN LATERAL (
                SELECT sum(amount_yen)::bigint AS payment_total,
                       bool_and(coalesce(settlement_policy IN ('BALANCE_TO_STANDARD', 'REIMBURSE_PERSONAL')
                           OR (settlement_policy IS NULL AND member_id IS NOT NULL), false)) AS all_payers_known,
                       jsonb_agg(jsonb_build_array(settlement_policy, member_id, amount_yen)) AS payments
                FROM (
                    SELECT payment.amount_yen,
                           CASE WHEN count(snapshot.member_id) = 1 THEN (array_agg(snapshot.member_id))[1] END AS member_id,
                           CASE WHEN count(snapshot.member_id) = count(snapshot.settlement_policy)
                                THEN min(snapshot.settlement_policy) END AS settlement_policy
                    FROM purchase_payments payment
                    LEFT JOIN purchase_payment_funding_snapshots snapshot
                      ON snapshot.household_id = $1 AND snapshot.purchase_id = p.id
                         AND snapshot.payment_line_no = payment.line_no
                    WHERE payment.household_id = $1 AND payment.purchase_id = p.id
                    GROUP BY payment.line_no, payment.amount_yen
                ) allocations
            ) l ON p.kind IS NULL
            LEFT JOIN LATERAL (
                SELECT jsonb_agg(DISTINCT d.source_kind ORDER BY d.source_kind) AS sources
                FROM source_documents d
                JOIN (
                    SELECT source_document_id FROM evidence_links WHERE household_id = $1 AND purchase_id = p.id
                    UNION
                    SELECT source_document_id FROM source_confirmations
                    WHERE household_id = $1 AND purchase_id = p.id AND status = 'confirmed'
                ) linked ON linked.source_document_id = d.id
                WHERE d.household_id = $1
            ) e ON true
        )
        SELECT purchase_id, revision, merchant, occurred_at, payer_kind, payer_member_id,
               amount_yen, item_count, uncategorized_item_count, has_missing_burden, burdens, legacy_payments, sources, reason
        FROM review
        WHERE ($6 IS NULL OR reason = $6
               OR ($6 = 'missing_burden' AND has_missing_burden)
               OR ($6 = 'no_items' AND item_count = 0)
               OR ($6 = 'uncategorized_items' AND uncategorized_item_count > 0))
          AND ($7 IS NULL OR sources ? $7)
        ORDER BY amount_yen DESC, occurred_at DESC, purchase_id
        ",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Nullable<Text>, _>(filters.merchant)
    .bind::<Nullable<BigInt>, _>(filters.minimum_amount_yen)
    .bind::<Nullable<BigInt>, _>(filters.maximum_amount_yen)
    .bind::<Nullable<Timestamptz>, _>(as_of)
    .bind::<Nullable<Text>, _>(filters.reason)
    .bind::<Nullable<Text>, _>(filters.source_kind)
    .load(conn)
    .await
}

pub struct PendingTotals {
    pub total_yen: i64,
    pub unknown: i64,
    pub missing: usize,
    pub known: ActualSettlement,
}

pub fn pending_totals(
    rows: &[PendingRow],
) -> Result<PendingTotals, SettlementQueryPersistenceError> {
    let mut total_yen = 0_i64;
    let mut unknown = 0_i64;
    let mut missing = 0;
    let mut expenses = Vec::new();
    for row in rows {
        total_yen = total_yen
            .checked_add(row.amount_yen)
            .ok_or(SettlementQueryPersistenceError::NumericOutOfRange)?;
        if row.has_missing_burden || row.reason == "missing_burden" {
            missing += 1;
        }
        match row.reason.as_str() {
            "unknown_payer" => {
                let amount = row
                    .amount_yen
                    .checked_abs()
                    .ok_or(SettlementQueryPersistenceError::NumericOutOfRange)?;
                unknown = unknown
                    .checked_add(amount)
                    .ok_or(SettlementQueryPersistenceError::NumericOutOfRange)?;
            }
            "missing_burden" => {}
            _ => {
                type SavedPayment = (Option<String>, Option<String>, i64);
                let payments_yen = match (row.payer_kind.as_str(), row.payer_member_id) {
                    ("MEMBER", Some(id)) => vec![(Payer::Member(id.to_string()), row.amount_yen)],
                    ("SHARED", None) => vec![(Payer::Shared, row.amount_yen)],
                    ("LEGACY", None) => {
                        let rows: Vec<SavedPayment> =
                            serde_json::from_value(row.legacy_payments.clone())
                                .map_err(|_| SettlementQueryPersistenceError::NumericOutOfRange)?;
                        rows.into_iter()
                            .map(|(policy, member, amount)| {
                                (
                                    crate::actual_settlement::legacy_payer(
                                        policy.as_deref(),
                                        member,
                                    ),
                                    amount,
                                )
                            })
                            .collect()
                    }
                    _ => return Err(SettlementQueryPersistenceError::NumericOutOfRange),
                };
                let burdens_yen: Vec<(String, i64)> =
                    serde_json::from_value(row.burdens.clone())
                        .map_err(|_| SettlementQueryPersistenceError::NumericOutOfRange)?;
                expenses.push(PurchaseExpense {
                    payments_yen,
                    amount_yen: row.amount_yen,
                    burdens_yen,
                });
            }
        }
    }
    let known = calculate_actual_settlement(expenses, [], [])
        .map_err(|_| SettlementQueryPersistenceError::NumericOutOfRange)?;
    Ok(PendingTotals {
        total_yen,
        unknown,
        missing,
        known,
    })
}
