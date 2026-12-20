use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use bookkeeping_application::actual_settlement::ActualSettlement;
use chrono::{DateTime, Utc};
use cross_context_postgres::{
    pending_settlement::{
        PendingFilters as PendingQuery, PendingRow, PendingTotals, pending_rows, pending_totals,
    },
    settlement_query::live_outstanding,
};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{Array, Bool, Jsonb, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::{AsyncPgConnection, PgPool};
use rmcp::ErrorData;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{HouseholdContext, read_contract::input_error};
use crate::{ApiState, SessionPrincipal, decode_relay_uuid, with_no_store};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PendingFilters {
    pub merchant: Option<String>,
    pub source_kind: Option<SourceKind>,
    pub reason: Option<PendingReason>,
    pub minimum_amount_yen: Option<i64>,
    pub maximum_amount_yen: Option<i64>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SourceKind {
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
pub(crate) enum PendingReason {
    UnknownPayer,
    MissingBurden,
    NeedsReview,
    NoItems,
    UncategorizedItems,
}

impl PendingReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::UnknownPayer => "unknown_payer",
            Self::MissingBurden => "missing_burden",
            Self::NeedsReview => "needs_review",
            Self::NoItems => "no_items",
            Self::UncategorizedItems => "uncategorized_items",
        }
    }
}

#[derive(QueryableByName)]
struct MemberName {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Text)]
    name: String,
}

#[derive(QueryableByName)]
struct SharedDepositDestination {
    #[diesel(sql_type = Bool)]
    available: bool,
    #[diesel(sql_type = Array<SqlUuid>)]
    active_members: Vec<Uuid>,
}

#[derive(QueryableByName)]
struct RecentSharedDeposits {
    #[diesel(sql_type = Jsonb)]
    deposits: Value,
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
    InvalidFilters,
    Unavailable,
    Amount,
}

impl From<diesel::result::Error> for ReadError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

fn error(reason: ReadError) -> ErrorData {
    match reason {
        ReadError::InvalidCursor => input_error(
            "cursor",
            "invalid_cursor",
            "Use a cursor from the same pending review filters.",
        ),
        ReadError::Unauthorized => ErrorData::invalid_params("Household is not available.", None),
        ReadError::InvalidFilters => {
            ErrorData::invalid_params("Check the shop and amount filters.", None)
        }
        ReadError::Database(error) => {
            tracing::warn!(%error, "Failed to read MCP review amounts");
            ErrorData::internal_error("Review amounts could not be loaded.", None)
        }
        ReadError::Amount => {
            ErrorData::internal_error("Review amounts could not be calculated.", None)
        }
        ReadError::Unavailable => ErrorData::internal_error("The database is unavailable.", None),
    }
}

async fn ensure_membership(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    actor_id: Uuid,
) -> Result<(), ReadError> {
    use diesel::OptionalExtension;
    let row = sql_query(
        "SELECT member_id AS actor_id FROM household_members
        WHERE household_id = $1 AND member_id = $2 AND left_at IS NULL",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(actor_id)
    .get_result::<Permission>(conn)
    .await
    .optional()?;
    if row.is_some_and(|r| r.actor_id == actor_id) {
        Ok(())
    } else {
        Err(ReadError::Unauthorized)
    }
}

struct PendingSnapshot {
    rows: Vec<PendingRow>,
    totals: PendingTotals,
    names: BTreeMap<String, String>,
}

impl PendingSnapshot {
    fn summary(&self) -> Value {
        json!({
            "count": self.rows.len(),
            "total_yen": self.totals.total_yen,
            "known_payer_effect": actuals_json(&self.totals.known, &self.names),
            "unknown_payer_yen": self.totals.unknown,
            "missing_burden_count": self.totals.missing,
        })
    }
}

async fn snapshot(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    filters: PendingFilters,
) -> Result<PendingSnapshot, ReadError> {
    if filters
        .merchant
        .as_ref()
        .is_some_and(|v| v.is_empty() || v.chars().count() > 200)
        || filters
            .minimum_amount_yen
            .zip(filters.maximum_amount_yen)
            .is_some_and(|(min, max)| min > max)
    {
        return Err(ReadError::InvalidFilters);
    }
    let mut conn = pool.get().await.map_err(|_| ReadError::Unavailable)?;
    conn.build_transaction()
        .repeatable_read()
        .read_only()
        .run(async |conn| {
            ensure_membership(conn, household_id, actor_id).await?;
            let query = PendingQuery {
                merchant: filters.merchant.as_deref(),
                source_kind: filters.source_kind.map(SourceKind::as_str),
                reason: filters.reason.map(PendingReason::as_str),
                minimum_amount_yen: filters.minimum_amount_yen,
                maximum_amount_yen: filters.maximum_amount_yen,
            };
            let rows = pending_rows(conn, household_id, &query, None).await?;
            let totals = pending_totals(&rows).map_err(|_| ReadError::Amount)?;
            let names = names(conn, household_id).await?;
            Ok(PendingSnapshot {
                rows,
                totals,
                names,
            })
        })
        .await
}

pub(super) async fn list_pending(
    pool: &PgPool,
    household: &HouseholdContext,
    filters: PendingFilters,
    first: usize,
    after: Option<Uuid>,
) -> Result<Value, ErrorData> {
    let data = snapshot(pool, household.household_id, household.actor_id, filters)
        .await
        .map_err(error)?;
    let rows = &data.rows;
    let start = if let Some(after) = after {
        rows.iter()
            .position(|row| row.purchase_id == after)
            .ok_or_else(|| error(ReadError::InvalidCursor))?
            + 1
    } else {
        0
    };
    let has_more = rows.len() > start + first;
    let next_cursor = has_more.then(|| rows[start + first - 1].purchase_id);
    let mut response = data.summary();
    response["has_more"] = json!(has_more);
    response["next_cursor"] = json!(next_cursor);
    response["purchases"] = json!(rows.iter().skip(start).take(first).map(|row| json!({
        "purchase_id": encode(NodeKind::Purchase, row.purchase_id).as_str(),
        "revision": row.revision, "merchant": row.merchant,
        "occurred_at": row.occurred_at, "amount_yen": row.amount_yen,
        "reason": row.reason, "source_kinds": row.sources,
        "item_count": row.item_count, "uncategorized_item_count": row.uncategorized_item_count,
        "has_missing_burden": row.has_missing_burden,
    })).collect::<Vec<_>>());
    Ok(response)
}

pub(crate) async fn web_summary(
    State(state): State<ApiState>,
    Path(raw_household_id): Path<String>,
    SessionPrincipal(actor): SessionPrincipal,
    Json(filters): Json<PendingFilters>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&raw_household_id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    with_no_store(summary(&state.pool, household_id, actor.member_id, filters).await)
}

pub(crate) async fn summary(
    pool: &PgPool,
    household_id: Uuid,
    member_id: Uuid,
    filters: PendingFilters,
) -> Response {
    match snapshot(pool, household_id, member_id, filters).await {
        Ok(data) => Json(data.summary()).into_response(),
        Err(ReadError::Unauthorized) => StatusCode::NOT_FOUND.into_response(),
        Err(ReadError::InvalidFilters) => StatusCode::BAD_REQUEST.into_response(),
        Err(ReadError::Database(error)) => {
            tracing::warn!(%error, "Failed to read filtered pending settlement");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        Err(ReadError::InvalidCursor | ReadError::Amount | ReadError::Unavailable) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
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
        ensure_membership(conn, household.household_id, household.actor_id).await?;
        let as_of = Utc::now();
        let confirmed = live_outstanding(conn, household.household_id, as_of).await
            .map_err(|reason| {
                tracing::warn!(?reason, "Failed to project the current MCP settlement");
                ReadError::Amount
            })?;
        let rows = pending_rows(conn, household.household_id, &PendingQuery::default(), Some(as_of)).await?;
        let totals = pending_totals(&rows).map_err(|_| ReadError::Amount)?;
        let names = names(conn, household.household_id).await?;
        let deposits = recent_shared_deposits(conn, household.household_id, as_of).await?;
        let destination = shared_deposit_destination(conn, household.household_id, &confirmed).await?;
        let shared_deposit_guidance = shared_deposit_guidance(&confirmed, &totals.known, &names, &destination);
        Ok(json!({
            "as_of": as_of,
            "recent_shared_deposits": deposits,
            "confirmed": actuals_json(&confirmed, &names),
            "payment_guidance": payment_guidance(&confirmed, &names, rows.len()),
            "shared_deposit_guidance": shared_deposit_guidance,
            "pending": {
                "count": rows.len(),
                "total_yen": totals.total_yen,
                "known_payer_effect": actuals_json(&totals.known, &names),
                "missing_burden_count": totals.missing,
            },
            "unknown_payer": { "confirmed_yen": confirmed.unknown_payer_yen, "pending_yen": totals.unknown },
        }))
    }).await.map_err(error)
}

async fn shared_deposit_destination(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    confirmed: &ActualSettlement,
) -> Result<SharedDepositDestination, diesel::result::Error> {
    let shared_activity = confirmed.shared_carry_yen != 0
        || confirmed.shared_deposits_yen != 0
        || confirmed.shared_expenses_yen != 0;
    sql_query(
        "WITH shared_pools AS (
            SELECT id, current_funding_version FROM pools WHERE household_id = $1 AND kind = 'SHARED'
        )
        SELECT (
            ($2 OR EXISTS (SELECT 1 FROM shared_pools WHERE current_funding_version IS NOT NULL))
            AND (SELECT count(*) FROM shared_pools) <= 1
            AND (SELECT count(*) FROM accounts a JOIN shared_pools p ON p.id = a.pool_id
                 WHERE a.household_id = $1 AND a.kind = 'BANK') <= 1
        ) AS available,
        ARRAY(SELECT member_id FROM household_members WHERE household_id = $1 AND left_at IS NULL ORDER BY member_id)
            AS active_members",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Bool, _>(shared_activity)
    .get_result(conn)
    .await
}

fn shared_deposit_guidance(
    confirmed: &ActualSettlement,
    pending: &ActualSettlement,
    names: &BTreeMap<String, String>,
    destination: &SharedDepositDestination,
) -> Option<Value> {
    if !destination.available {
        return None;
    }
    let deposits = destination
        .active_members
        .iter()
        .filter_map(|uuid| {
            let id = uuid.to_string();
            let net = confirmed
                .members
                .get(&id)
                .map_or(0, |balance| balance.net_yen);
            let pending_effect = pending
                .members
                .get(&id)
                .map_or(0, |balance| balance.net_yen);
            let amount = net.min(0).unsigned_abs();
            let outlook = (i128::from(net) + i128::from(pending_effect))
                .min(0)
                .unsigned_abs();
            if amount == 0 && outlook == 0 {
                return None;
            }
            let member_name = names.get(&id).map_or("元メンバー", String::as_str);
            let pending_included = u64::try_from(outlook).ok().filter(|value| *value != amount);
            Some(json!({
                "member_id": public_member_id(&id),
                "member_name": member_name,
                "destination": "shared_account",
                "amount_yen": amount,
                "including_pending_yen": pending_included,
            }))
        })
        .collect::<Vec<_>>();
    Some(json!({
        "deposits": deposits,
        "recorded_shared_carry_yen": confirmed.shared_carry_yen,
    }))
}

async fn names(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
) -> Result<BTreeMap<String, String>, diesel::result::Error> {
    Ok(sql_query(
        "SELECT m.id, COALESCE(hm.display_name_override, m.display_name) AS name FROM members m
        JOIN household_members hm ON m.id = hm.member_id WHERE hm.household_id = $1",
    )
    .bind::<SqlUuid, _>(household_id)
    .load::<MemberName>(conn)
    .await?
    .into_iter()
    .map(|r| (r.id.to_string(), r.name))
    .collect())
}

fn actuals_json(actuals: &ActualSettlement, names: &BTreeMap<String, String>) -> Value {
    let members = actuals
        .members
        .iter()
        .map(|(id, amounts)| {
            let member_id = public_member_id(id);
            json!({
                "member_id": member_id, "member_name": names.get(id),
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

async fn recent_shared_deposits(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    as_of: DateTime<Utc>,
) -> Result<Value, diesel::result::Error> {
    sql_query(
        "SELECT COALESCE(jsonb_agg(to_jsonb(recent) ORDER BY occurred_at DESC, deposit_id DESC), '[]') AS deposits
        FROM (
            SELECT id AS deposit_id, revision, member_id, amount_yen, occurred_at, description
            FROM current_shared_deposits
            WHERE household_id = $1 AND state = 'active' AND occurred_at < $2
            ORDER BY occurred_at DESC, id DESC LIMIT 25
        ) recent",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Timestamptz, _>(as_of)
    .get_result::<RecentSharedDeposits>(conn)
    .await
    .map(|result| {
        let mut deposits = result.deposits;
        if let Some(rows) = deposits.as_array_mut() {
            for row in rows {
                if let Some(id) = row.get("member_id").and_then(Value::as_str) {
                    row["member_id"] = Value::String(public_member_id(id));
                }
            }
        }
        deposits
    })
}

fn public_member_id(id: &str) -> String {
    Uuid::parse_str(id).map_or_else(
        |_| id.to_owned(),
        |uuid| encode(NodeKind::Member, uuid).to_string(),
    )
}

#[derive(Serialize)]
struct DirectedBalance<'a> {
    member_id: String,
    member_name: &'a str,
    amount_yen: u64,
}

fn payment_guidance(
    confirmed: &ActualSettlement,
    names: &BTreeMap<String, String>,
    pending_count: usize,
) -> Value {
    let mut payers = Vec::new();
    let mut recipients = Vec::new();
    for (id, balance) in &confirmed.members {
        let side = match balance.net_yen.cmp(&0) {
            std::cmp::Ordering::Less => &mut payers,
            std::cmp::Ordering::Equal => continue,
            std::cmp::Ordering::Greater => &mut recipients,
        };
        side.push(DirectedBalance {
            member_id: public_member_id(id),
            member_name: names.get(id).map_or("元メンバー", String::as_str),
            amount_yen: balance.net_yen.unsigned_abs(),
        });
    }
    let total = |rows: &[DirectedBalance<'_>]| {
        rows.iter()
            .map(|row| u128::from(row.amount_yen))
            .sum::<u128>()
    };
    // 残りの共用資金や支払い元が未確認の取引があると、メンバー別の差額だけでは送金先を決められない。
    let complete = confirmed.shared_carry_yen == 0
        && confirmed.unknown_payer_yen == 0
        && total(&payers) == total(&recipients);
    let transfers = match (complete, payers.as_slice(), recipients.as_slice()) {
        (true, [payer], recipients) => recipients
            .iter()
            .map(|recipient| (payer, recipient, recipient.amount_yen))
            .collect::<Vec<_>>(),
        (true, payers, [recipient]) => payers
            .iter()
            .map(|payer| (payer, recipient, payer.amount_yen))
            .collect(),
        _ => Vec::new(),
    };
    let mut sentences = Vec::new();
    if !transfers.is_empty() {
        for (from, to, amount) in &transfers {
            sentences.push(format!(
                "確定分の精算は{}から{}へ{amount}円です。",
                from.member_name, to.member_name,
            ));
        }
    } else {
        for (rows, direction) in [(&payers, "支払う"), (&recipients, "受け取る")] {
            for row in rows {
                sentences.push(format!(
                    "{}は{}円を{direction}側です。",
                    row.member_name, row.amount_yen
                ));
            }
        }
        if !payers.is_empty() || !recipients.is_empty() {
            sentences.push("集計額だけでは送金先を一意に決められません。".into());
        } else if complete {
            sentences.push("確定分に未精算額はありません。".into());
        }
    }
    match confirmed.shared_carry_yen.cmp(&0) {
        std::cmp::Ordering::Less => sentences.push(format!(
            "共用には{}円の不足があります。",
            confirmed.shared_carry_yen.unsigned_abs(),
        )),
        std::cmp::Ordering::Greater => sentences.push(format!(
            "共用には{}円が残っています。",
            confirmed.shared_carry_yen,
        )),
        std::cmp::Ordering::Equal => {}
    }
    if confirmed.unknown_payer_yen != 0 {
        sentences.push(format!(
            "確定分のうち、支払い元が未確認の{}円は送金額に含めていません。",
            confirmed.unknown_payer_yen,
        ));
    }
    if pending_count != 0 {
        sentences.push(format!(
            "確認待ちの取引{pending_count}件は送金額に含めていません。"
        ));
    }
    json!({
        "summary": sentences.concat(),
        "pay": payers,
        "receive": recipients,
        "transfers": transfers.into_iter().map(|(from, to, amount)| json!({
            "from_member_id": from.member_id, "from_member_name": from.member_name,
            "to_member_id": to.member_id, "to_member_name": to.member_name,
            "amount_yen": amount,
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookkeeping_application::actual_settlement::MemberActuals;

    #[test]
    fn shared_deposit_guidance_preserves_credits_and_keeps_pending_separate() {
        let payer = Uuid::from_u128(1);
        let creditor = Uuid::from_u128(2);
        let member = |net_yen| MemberActuals {
            net_yen,
            ..Default::default()
        };
        let confirmed = ActualSettlement {
            members: BTreeMap::from([
                (payer.to_string(), member(-750)),
                (creditor.to_string(), member(1050)),
            ]),
            shared_carry_yen: 300,
            ..Default::default()
        };
        let pending = ActualSettlement {
            members: BTreeMap::from([(payer.to_string(), member(-100))]),
            ..Default::default()
        };
        let names = BTreeMap::from([(payer.to_string(), "支払メンバー".into())]);
        let available = SharedDepositDestination {
            available: true,
            active_members: vec![payer, creditor],
        };
        let result = shared_deposit_guidance(&confirmed, &pending, &names, &available).unwrap();
        assert_eq!(result["recorded_shared_carry_yen"], 300);
        assert_eq!(
            result["deposits"],
            json!([{
                "member_id": public_member_id(&payer.to_string()),
                "member_name": "支払メンバー",
                "destination": "shared_account",
                "amount_yen": 750,
                "including_pending_yen": 850,
            }]),
        );
        assert!(
            shared_deposit_guidance(
                &confirmed,
                &pending,
                &names,
                &SharedDepositDestination {
                    available: false,
                    ..available
                },
            )
            .is_none()
        );
    }

    #[test]
    fn payment_guidance_names_the_parties_and_keeps_pending_purchases_separate() {
        let a = Uuid::from_u128(1).to_string();
        let b = Uuid::from_u128(2).to_string();
        let c = Uuid::from_u128(3).to_string();
        let names = BTreeMap::from([
            (a.clone(), "あゆ".into()),
            (b.clone(), "りょうた".into()),
            (c.clone(), "もう一人".into()),
        ]);
        let mut confirmed = ActualSettlement::default();
        for (id, net_yen) in [(&a, 400), (&b, -600), (&c, 200)] {
            confirmed.members.insert(
                id.clone(),
                MemberActuals {
                    net_yen,
                    ..Default::default()
                },
            );
        }
        let guidance = payment_guidance(&confirmed, &names, 1);
        assert_eq!(
            guidance["transfers"][0]["from_member_id"],
            public_member_id(&b)
        );
        assert_eq!(
            guidance["transfers"][0]["to_member_id"],
            public_member_id(&a)
        );
        assert_eq!(guidance["transfers"][0]["amount_yen"], 400);
        assert_eq!(guidance["transfers"][1]["amount_yen"], 200);
        assert!(
            guidance["summary"]
                .as_str()
                .unwrap()
                .contains("りょうたからあゆへ400円")
        );
        assert!(
            guidance["summary"]
                .as_str()
                .unwrap()
                .contains("確認待ちの取引1件")
        );

        confirmed.shared_carry_yen = -100;
        confirmed.unknown_payer_yen = 50;
        confirmed.members.get_mut(&b).unwrap().net_yen = -700;
        let guidance = payment_guidance(&confirmed, &names, 0);
        assert_eq!(guidance["transfers"], json!([]));
        assert_eq!(guidance["pay"][0]["amount_yen"], 700);
        assert!(
            guidance["summary"]
                .as_str()
                .unwrap()
                .contains("共用には100円の不足")
        );
        assert!(
            guidance["summary"]
                .as_str()
                .unwrap()
                .contains("支払い元が未確認の50円")
        );

        confirmed.shared_carry_yen = 0;
        confirmed.unknown_payer_yen = 0;
        confirmed.members.get_mut(&b).unwrap().net_yen = -400;
        confirmed.members.insert(
            Uuid::from_u128(4).to_string(),
            MemberActuals {
                net_yen: -200,
                ..Default::default()
            },
        );
        assert_eq!(
            payment_guidance(&confirmed, &names, 0)["transfers"],
            json!([])
        );
    }
}
