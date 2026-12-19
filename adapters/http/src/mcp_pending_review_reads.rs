use bookkeeping_application::actual_settlement::{
    ActualSettlement, Payer, PurchaseExpense, calculate_actual_settlement,
};
use chrono::{DateTime, Utc};
use cross_context_postgres::settlement_query::live_outstanding;
use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_postgres_common::{AsyncPgConnection, PgPool};
use rmcp::ErrorData;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::HouseholdContext;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PendingFilters {
    pub merchant: Option<String>,
    pub source_kind: Option<SourceKind>,
    pub reason: Option<PendingReason>,
    pub minimum_amount_yen: Option<i64>,
    pub maximum_amount_yen: Option<i64>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum SourceKind {
    Receipt,
    Order,
    Email,
    Card,
    Bank,
}

impl SourceKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Receipt => "receipt",
            Self::Order => "order",
            Self::Email => "email",
            Self::Card => "card",
            Self::Bank => "bank",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PendingReason {
    UnknownPayer,
    MissingBurden,
    NeedsReview,
}

impl PendingReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::UnknownPayer => "unknown_payer",
            Self::MissingBurden => "missing_burden",
            Self::NeedsReview => "needs_review",
        }
    }
}

#[derive(QueryableByName)]
struct PendingRow {
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    merchant: String,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Text)]
    payer_kind: String,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    payer_member_id: Option<Uuid>,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
    #[diesel(sql_type = Jsonb)]
    burdens: Value,
    #[diesel(sql_type = Jsonb)]
    sources: Value,
    #[diesel(sql_type = Text)]
    reason: String,
}

#[derive(QueryableByName)]
struct MemberName {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Text)]
    name: String,
}

#[derive(QueryableByName)]
struct Permission {
    #[diesel(sql_type = SqlUuid)]
    actor_id: Uuid,
}

#[derive(Debug)]
enum ReadError {
    Database(diesel::result::Error),
    Unauthorized,
    InvalidCursor,
    Amount,
}

impl From<diesel::result::Error> for ReadError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

fn error(reason: ReadError) -> ErrorData {
    match reason {
        ReadError::InvalidCursor => {
            ErrorData::invalid_params("Use a cursor from the same pending review filters.", None)
        }
        ReadError::Unauthorized => ErrorData::invalid_params("Household is not available.", None),
        ReadError::Database(error) => {
            tracing::warn!(%error, "Failed to read MCP review amounts");
            ErrorData::internal_error("Review amounts could not be loaded.", None)
        }
        ReadError::Amount => {
            ErrorData::internal_error("Review amounts could not be calculated.", None)
        }
    }
}

async fn ensure_membership(
    conn: &mut AsyncPgConnection,
    household: &HouseholdContext,
) -> Result<(), ReadError> {
    use diesel::OptionalExtension;
    let row = sql_query(
        "SELECT member_id AS actor_id FROM household_members
        WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL",
    )
    .bind::<SqlUuid, _>(household.household_id)
    .bind::<SqlUuid, _>(household.actor_id)
    .get_result::<Permission>(conn)
    .await
    .optional()?;
    if row.is_some_and(|r| r.actor_id == household.actor_id) {
        Ok(())
    } else {
        Err(ReadError::Unauthorized)
    }
}

pub(super) async fn list_pending(
    pool: &PgPool,
    household: &HouseholdContext,
    filters: PendingFilters,
    first: usize,
    after: Option<Uuid>,
) -> Result<Value, ErrorData> {
    if filters
        .merchant
        .as_ref()
        .is_some_and(|v| v.is_empty() || v.len() > 200)
        || filters
            .minimum_amount_yen
            .zip(filters.maximum_amount_yen)
            .is_some_and(|(min, max)| min > max)
    {
        return Err(ErrorData::invalid_params(
            "Check the shop and amount filters.",
            None,
        ));
    }

    let mut conn = pool
        .get()
        .await
        .map_err(|_| ErrorData::internal_error("The database is unavailable.", None))?;
    conn.build_transaction().repeatable_read().read_only().run(async |conn| {
        ensure_membership(conn, household).await?;
        let rows = pending_rows(conn, household.household_id, &filters, None).await?;
        let totals = pending_totals(&rows)?;
        let start = if let Some(after) = after {
            rows.iter().position(|row| row.purchase_id == after).ok_or(ReadError::InvalidCursor)? + 1
        } else { 0 };
        let has_more = rows.len() > start + first;
        let next_cursor = has_more.then(|| rows[start + first - 1].purchase_id);
        let names = names(conn, household.household_id).await?;
        Ok(json!({
            "count": rows.len(),
            "total_yen": totals.total_yen,
            "known_payer_effect": actuals_json(&totals.known, &names),
            "unknown_payer_yen": totals.unknown,
            "missing_burden_count": totals.missing,
            "has_more": has_more,
            "next_cursor": next_cursor,
            "purchases": rows.iter().skip(start).take(first).map(|row| json!({
                "purchase_id": row.purchase_id, "revision": row.revision, "merchant": row.merchant,
                "occurred_at": row.occurred_at, "amount_yen": row.amount_yen,
                "reason": row.reason, "source_kinds": row.sources,
            })).collect::<Vec<_>>(),
        }))
    }).await.map_err(error)
}

pub(super) async fn get_settlement(
    pool: &PgPool,
    household: &HouseholdContext,
) -> Result<Value, ErrorData> {
    let mut conn = pool
        .get()
        .await
        .map_err(|_| ErrorData::internal_error("The database is unavailable.", None))?;
    conn.build_transaction().repeatable_read().read_only().run(async |conn| {
        ensure_membership(conn, household).await?;
        let as_of = Utc::now();
        let confirmed = live_outstanding(conn, household.household_id, as_of).await
            .map_err(|reason| {
                tracing::warn!(?reason, "Failed to project the current MCP settlement");
                ReadError::Amount
            })?;
        let rows = pending_rows(conn, household.household_id, &PendingFilters::default(), Some(as_of)).await?;
        let totals = pending_totals(&rows)?;
        // 現在の精算は支払い元がUNKNOWNの未転記分を別枠で集計済みのため、確定分へ二重に含めない。
        let confirmed_unknown = confirmed.unknown_payer_yen.checked_sub(totals.already_in_current)
            .filter(|value| *value >= 0)
            .ok_or(ReadError::Amount)?;
        let names = names(conn, household.household_id).await?;
        Ok(json!({
            "as_of": as_of,
            "confirmed": actuals_json(&confirmed, &names),
            "pending": {
                "count": rows.len(),
                "total_yen": totals.total_yen,
                "known_payer_effect": actuals_json(&totals.known, &names),
                "missing_burden_count": totals.missing,
            },
            "unknown_payer": { "confirmed_yen": confirmed_unknown, "pending_yen": totals.unknown },
        }))
    }).await.map_err(error)
}

async fn pending_rows(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    filters: &PendingFilters,
    as_of: Option<DateTime<Utc>>,
) -> Result<Vec<PendingRow>, diesel::result::Error> {
    sql_query(
        r"
        WITH candidate AS (
            SELECT p.id, p.revision, p.merchant, p.occurred_at, p.status,
                   payer.kind, payer.member_id,
                   COALESCE(t.amount, 0) AS amount_yen
            FROM purchases p
            LEFT JOIN purchase_payers payer
              ON payer.household_id = p.household_id AND payer.purchase_id = p.id
            LEFT JOIN LATERAL (
                SELECT sum(i.amount_yen)::bigint AS amount
                FROM purchase_items i WHERE i.household_id = p.household_id AND i.purchase_id = p.id
            ) t ON true
            WHERE p.household_id = $1 AND p.review_status = 'pending'
              AND ($2 IS NULL OR strpos(lower(p.merchant), lower($2)) > 0)
              AND ($3 IS NULL OR COALESCE(t.amount, 0) >= $3)
              AND ($4 IS NULL OR COALESCE(t.amount, 0) <= $4)
              AND ($5 IS NULL OR p.occurred_at < $5)
        ), review AS (
            SELECT p.id AS purchase_id, p.revision, p.merchant, p.occurred_at, p.status,
                   COALESCE(p.kind, 'UNSET') AS payer_kind, p.member_id AS payer_member_id,
                   p.amount_yen, COALESCE(b.burdens, '[]'::jsonb) AS burdens,
                   COALESCE(e.sources, '[]'::jsonb) AS sources,
                   CASE
                       WHEN p.kind IS NULL OR p.kind = 'UNKNOWN' THEN 'unknown_payer'
                       WHEN NOT EXISTS (
                           SELECT 1 FROM purchase_items i WHERE i.household_id = $1 AND i.purchase_id = p.id
                       ) OR EXISTS (
                           SELECT 1 FROM purchase_items i
                           WHERE i.household_id = $1 AND i.purchase_id = p.id
                             AND i.amount_yen IS DISTINCT FROM (
                                 SELECT sum(a.amount_yen) FROM purchase_item_member_allocations a
                                 WHERE a.household_id = i.household_id AND a.purchase_id = i.purchase_id
                                   AND a.item_id = i.id
                             )
                       ) THEN 'missing_burden'
                       ELSE 'needs_review'
                   END AS reason
            FROM candidate p
            LEFT JOIN LATERAL (
                SELECT jsonb_agg(jsonb_build_array(a.member_id, a.amount_yen) ORDER BY a.member_id) AS burdens
                FROM (
                    SELECT member_id, sum(amount_yen)::bigint AS amount_yen
                    FROM purchase_item_member_allocations WHERE household_id = $1 AND purchase_id = p.id
                    GROUP BY member_id
                ) a
            ) b ON true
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
        SELECT purchase_id, revision, merchant, occurred_at, status, payer_kind, payer_member_id,
               amount_yen, burdens, sources, reason
        FROM review WHERE ($6 IS NULL OR reason = $6) AND ($7 IS NULL OR sources ? $7)
        ORDER BY amount_yen DESC, occurred_at DESC, purchase_id
        ",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Nullable<Text>, _>(filters.merchant.as_deref())
    .bind::<Nullable<BigInt>, _>(filters.minimum_amount_yen)
    .bind::<Nullable<BigInt>, _>(filters.maximum_amount_yen)
    .bind::<Nullable<Timestamptz>, _>(as_of)
    .bind::<Nullable<Text>, _>(filters.reason.map(PendingReason::as_str))
    .bind::<Nullable<Text>, _>(filters.source_kind.map(SourceKind::as_str))
    .load(conn)
    .await
}

struct PendingTotals {
    total_yen: i64,
    unknown: i64,
    already_in_current: i64,
    missing: usize,
    known: ActualSettlement,
}

fn pending_totals(rows: &[PendingRow]) -> Result<PendingTotals, ReadError> {
    let mut total_yen = 0_i64;
    let mut unknown = 0_i64;
    let mut already_in_current = 0_i64;
    let mut missing = 0;
    let mut expenses = Vec::new();
    for row in rows {
        total_yen = total_yen
            .checked_add(row.amount_yen)
            .ok_or(ReadError::Amount)?;
        match row.reason.as_str() {
            "unknown_payer" => {
                let amount = row.amount_yen.checked_abs().ok_or(ReadError::Amount)?;
                unknown = unknown.checked_add(amount).ok_or(ReadError::Amount)?;
                if row.payer_kind == "UNKNOWN" && row.status == "DRAFT" {
                    already_in_current = already_in_current
                        .checked_add(amount)
                        .ok_or(ReadError::Amount)?;
                }
            }
            "missing_burden" => missing += 1,
            _ => {
                let payer = match (row.payer_kind.as_str(), row.payer_member_id) {
                    ("MEMBER", Some(id)) => Payer::Member(id.to_string()),
                    ("SHARED", None) => Payer::Shared,
                    _ => return Err(ReadError::Amount),
                };
                let burdens_yen: Vec<(String, i64)> =
                    serde_json::from_value(row.burdens.clone()).map_err(|_| ReadError::Amount)?;
                expenses.push(PurchaseExpense {
                    payments_yen: vec![(payer, row.amount_yen)],
                    amount_yen: row.amount_yen,
                    burdens_yen,
                });
            }
        }
    }
    let known = calculate_actual_settlement(expenses, [], []).map_err(|_| ReadError::Amount)?;
    Ok(PendingTotals {
        total_yen,
        unknown,
        already_in_current,
        missing,
        known,
    })
}

async fn names(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
) -> Result<std::collections::BTreeMap<String, String>, diesel::result::Error> {
    Ok(sql_query(
        "SELECT m.id, m.display_name AS name FROM members m
        JOIN household_members hm ON m.id = hm.member_id WHERE hm.household_id = $1",
    )
    .bind::<SqlUuid, _>(household_id)
    .load::<MemberName>(conn)
    .await?
    .into_iter()
    .map(|r| (r.id.to_string(), r.name))
    .collect())
}

fn actuals_json(
    actuals: &ActualSettlement,
    names: &std::collections::BTreeMap<String, String>,
) -> Value {
    let members = actuals
        .members
        .iter()
        .map(|(id, amounts)| {
            json!({
                "member_id": id, "member_name": names.get(id),
                "personal_payments_yen": amounts.personal_payments_yen,
                "cost_share_yen": amounts.cost_share_yen,
                "shared_deposits_yen": amounts.shared_deposits_yen,
                "settled_yen": amounts.settled_yen, "net_yen": amounts.net_yen,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "members": members,
        "shared_deposits_yen": actuals.shared_deposits_yen,
        "shared_expenses_yen": actuals.shared_expenses_yen,
        "shared_carry_yen": actuals.shared_carry_yen,
    })
}
