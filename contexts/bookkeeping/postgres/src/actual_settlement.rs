use std::{collections::BTreeMap, ops::Range};

use bookkeeping_application::actual_settlement::{
    ActualSettlement, Contribution, Payer, PersonalSettlement, PurchaseExpense,
    calculate_actual_settlement,
};
use bookkeeping_domain::review::ReviewStatus;
use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncPgConnection, RunQueryDsl};
use uuid::Uuid;

use crate::settlement_query::SettlementQueryPersistenceError as Error;

#[derive(QueryableByName)]
struct PurchaseRow {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
    #[diesel(sql_type = Nullable<Text>)]
    payer_kind: Option<String>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    payer_member_id: Option<Uuid>,
}

#[derive(QueryableByName)]
struct PaymentRow {
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    member_id: Option<Uuid>,
    #[diesel(sql_type = Nullable<Text>)]
    settlement_policy: Option<String>,
}

#[derive(QueryableByName)]
struct BurdenRow {
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
}

#[derive(QueryableByName)]
struct ContributionRow {
    #[diesel(sql_type = diesel::sql_types::Bool)]
    direct: bool,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
}

#[derive(QueryableByName)]
struct TransferRow {
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = SqlUuid)]
    from_member_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    to_member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActualsPeriod {
    pub current: ActualSettlement,
    pub cumulative: ActualSettlement,
    pub canonical: bool,
}

pub(crate) async fn load_actuals(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<ActualsPeriod, Error> {
    let end = utc_start(end)?;
    load_actuals_through(conn, household_id, utc_start(start)?, end, end, false).await
}

pub(crate) async fn load_live_actuals(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    start: NaiveDate,
    end: NaiveDate,
    as_of: DateTime<Utc>,
) -> Result<ActualsPeriod, Error> {
    load_actuals_through(
        conn,
        household_id,
        utc_start(start)?,
        utc_start(end)?,
        as_of,
        true,
    )
    .await
}

pub(crate) async fn load_live_outstanding(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    as_of: DateTime<Utc>,
) -> Result<ActualSettlement, Error> {
    load_actuals_through(conn, household_id, as_of, as_of, as_of, true)
        .await
        .map(|actuals| actuals.cumulative)
}

async fn load_actuals_through(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    start: DateTime<Utc>,
    month_end: DateTime<Utc>,
    cumulative_end: DateTime<Utc>,
    by_purchase_date: bool,
) -> Result<ActualsPeriod, Error> {
    let end = month_end.max(cumulative_end);
    let confirmed = ReviewStatus::Confirmed.as_str();
    let mut purchases = sql_query(
        "SELECT p.id, p.occurred_at, sum(i.amount_yen)::bigint AS amount_yen,
                payer.kind AS payer_kind, payer.member_id AS payer_member_id
         FROM purchases p
         JOIN purchase_items i ON i.household_id = p.household_id AND i.purchase_id = p.id
         LEFT JOIN purchase_payers payer
             ON payer.household_id = p.household_id AND payer.purchase_id = p.id
         WHERE p.household_id = $1 AND p.occurred_at < $2
           AND p.status = 'POSTED' AND p.review_status = $3
         GROUP BY p.id, payer.kind, payer.member_id",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Timestamptz, _>(end)
    .bind::<Text, _>(confirmed)
    .load::<PurchaseRow>(conn)
    .await?;
    let corrections = sql_query(
        "SELECT c.id,
                CASE WHEN $4 THEN p.occurred_at
                     ELSE c.effective_period_start::timestamp AT TIME ZONE 'Asia/Tokyo' END AS occurred_at,
                c.amount_delta_yen AS amount_yen, payer.kind AS payer_kind, payer.member_id AS payer_member_id
         FROM purchase_corrections c
         JOIN purchases p ON p.household_id = c.household_id AND p.id = c.purchase_id
         LEFT JOIN purchase_payers payer
             ON payer.household_id = p.household_id AND payer.purchase_id = p.id
         WHERE c.household_id = $1
           AND (CASE WHEN $4 THEN p.occurred_at
                     ELSE c.effective_period_start::timestamp AT TIME ZONE 'Asia/Tokyo' END) < $2
           AND p.status = 'POSTED' AND p.review_status = $3",
    ).bind::<SqlUuid, _>(household_id)
        .bind::<Timestamptz, _>(end).bind::<Text, _>(confirmed)
        .bind::<diesel::sql_types::Bool, _>(by_purchase_date).load::<PurchaseRow>(conn).await?;
    let correction_ids = corrections.iter().map(|row| row.id).collect::<Vec<_>>();
    let purchase_ids = purchases.iter().map(|row| row.id).collect::<Vec<_>>();
    let legacy_ids = purchases
        .iter()
        .filter(|row| row.payer_kind.is_none())
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let mut payment_rows = sql_query(
        "SELECT p.purchase_id, p.amount_yen,
                CASE WHEN count(s.member_id) = 1 THEN (array_agg(s.member_id))[1]
                     ELSE NULL END AS member_id,
                CASE WHEN count(s.member_id) = count(s.settlement_policy) THEN min(s.settlement_policy)
                     ELSE NULL END AS settlement_policy
         FROM purchase_payments p
         LEFT JOIN purchase_payment_funding_snapshots s
             ON s.household_id = p.household_id AND s.purchase_id = p.purchase_id
             AND s.payment_line_no = p.line_no
         WHERE p.household_id = $1 AND p.purchase_id = ANY($2)
         GROUP BY p.purchase_id, p.line_no",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<diesel::sql_types::Array<SqlUuid>, _>(&legacy_ids)
    .load::<PaymentRow>(conn)
    .await?;
    let legacy_correction_ids = corrections
        .iter()
        .filter(|row| row.payer_kind.is_none())
        .map(|row| row.id)
        .collect::<Vec<_>>();
    payment_rows.extend(sql_query(
        "SELECT c.id AS purchase_id,
                (CASE WHEN c.amount_delta_yen < 0 THEN -v.amount_yen ELSE v.amount_yen END) AS amount_yen,
                CASE WHEN count(DISTINCT s.member_id) = 1 THEN (array_agg(s.member_id))[1]
                     ELSE NULL END AS member_id,
                CASE WHEN count(s.member_id) = count(s.settlement_policy) THEN min(s.settlement_policy)
                     ELSE NULL END AS settlement_policy
         FROM purchase_corrections c
         JOIN purchase_correction_payments v ON v.household_id = c.household_id AND v.correction_id = c.id
         LEFT JOIN purchase_payment_funding_snapshots s ON s.household_id = c.household_id
             AND s.purchase_id = c.purchase_id AND s.account_id = v.account_id
         WHERE c.household_id = $1 AND c.id = ANY($2)
         GROUP BY c.id, v.line_no, v.amount_yen",
    ).bind::<SqlUuid, _>(household_id)
        .bind::<diesel::sql_types::Array<SqlUuid>, _>(&legacy_correction_ids)
        .load::<PaymentRow>(conn).await?);
    let mut burden_rows = sql_query(
        "WITH allocations AS (
             SELECT purchase_id, member_id, amount_yen
             FROM purchase_item_member_allocations
             WHERE household_id = $1 AND purchase_id = ANY($2)
             UNION ALL
             SELECT b.purchase_id, b.member_id, b.amount_yen
             FROM purchase_member_burdens b
             WHERE b.household_id = $1 AND b.purchase_id = ANY($2)
               AND NOT EXISTS (
                 SELECT FROM purchase_item_member_allocations a
                 WHERE a.household_id = b.household_id AND a.purchase_id = b.purchase_id
                   AND a.item_id = b.item_id
               )
         )
         SELECT purchase_id, member_id, sum(amount_yen)::bigint AS amount_yen
         FROM allocations GROUP BY purchase_id, member_id",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<diesel::sql_types::Array<SqlUuid>, _>(&purchase_ids)
    .load::<BurdenRow>(conn)
    .await?;
    burden_rows.extend(sql_query(
        "SELECT correction_id AS purchase_id, member_id, sum(amount_delta_yen)::bigint AS amount_yen
         FROM correction_member_burdens
         WHERE household_id = $1 AND correction_id = ANY($2)
         GROUP BY correction_id, member_id",
    ).bind::<SqlUuid, _>(household_id)
        .bind::<diesel::sql_types::Array<SqlUuid>, _>(&correction_ids)
        .load::<BurdenRow>(conn).await?);
    purchases.extend(corrections);
    let adjustments = sql_query(
        "SELECT a.id, CASE WHEN $3 THEN p.occurred_at ELSE a.occurred_at END AS occurred_at,
                a.amount_delta_yen AS amount_yen, a.payer_kind, a.payer_member_id
         FROM recorded_purchase_adjustments a
         JOIN purchases p ON p.household_id = a.household_id AND p.id = a.purchase_id
         WHERE a.household_id = $1
           AND (CASE WHEN $3 THEN p.occurred_at ELSE a.occurred_at END) < $2",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Timestamptz, _>(end)
    .bind::<diesel::sql_types::Bool, _>(by_purchase_date)
    .load::<PurchaseRow>(conn)
    .await?;
    let adjustment_ids = adjustments.iter().map(|row| row.id).collect::<Vec<_>>();
    burden_rows.extend(
        sql_query(
            "SELECT adjustment_id AS purchase_id, member_id, amount_delta_yen AS amount_yen
             FROM recorded_purchase_adjustment_member_deltas
             WHERE household_id = $1 AND adjustment_id = ANY($2)",
        )
        .bind::<SqlUuid, _>(household_id)
        .bind::<diesel::sql_types::Array<SqlUuid>, _>(&adjustment_ids)
        .load::<BurdenRow>(conn)
        .await?,
    );
    purchases.extend(adjustments);

    let deposits = sql_query(
        "SELECT entry.occurred_at, entry.from_member_id AS member_id, entry.amount_yen, false AS direct
         FROM ledger_entries entry
         JOIN pools pool ON pool.household_id = entry.household_id AND pool.id = entry.pool_id
         WHERE entry.household_id = $1 AND entry.source_kind = 'FUNDING' AND entry.occurred_at < $2
           AND entry.from_member_id IS NOT NULL AND pool.kind = 'SHARED'
         UNION ALL
         SELECT occurred_at, member_id, amount_yen, true AS direct
         FROM current_shared_deposits WHERE household_id = $1 AND state = 'active' AND occurred_at < $2",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Timestamptz, _>(end)
    .load::<ContributionRow>(conn)
    .await?;
    let repayments = sql_query(
        "SELECT j.occurred_at, t.from_member_id, t.to_member_id, t.amount_yen
         FROM transfers t JOIN journals j ON j.household_id = t.household_id AND j.id = t.journal_id
         WHERE t.household_id = $1 AND j.occurred_at < $2
           AND kind = 'ADVANCE' AND settlement_treatment = 'normal' AND review_status = $3",
    )
    .bind::<SqlUuid, _>(household_id)
    .bind::<Timestamptz, _>(end)
    .bind::<Text, _>(confirmed)
    .load::<TransferRow>(conn)
    .await?;
    assemble(
        start..month_end,
        cumulative_end,
        purchases,
        payment_rows,
        burden_rows,
        deposits,
        repayments,
    )
}

pub(crate) fn legacy_payer(policy: Option<&str>, member_id: Option<String>) -> Payer {
    match (policy, member_id) {
        (Some("BALANCE_TO_STANDARD" | "REIMBURSE_PERSONAL"), _) => Payer::Shared,
        (None, Some(member_id)) => Payer::Member(member_id),
        _ => Payer::Unknown,
    }
}

fn assemble(
    month: Range<DateTime<Utc>>,
    cumulative_end: DateTime<Utc>,
    purchases: Vec<PurchaseRow>,
    payment_rows: Vec<PaymentRow>,
    burden_rows: Vec<BurdenRow>,
    deposits: Vec<ContributionRow>,
    repayments: Vec<TransferRow>,
) -> Result<ActualsPeriod, Error> {
    let canonical = purchases.iter().any(|row| row.payer_kind.is_some())
        || deposits.iter().any(|row| row.direct);
    let mut payments = BTreeMap::<Uuid, Vec<(Payer, i64)>>::new();
    for row in payment_rows {
        let payer = legacy_payer(
            row.settlement_policy.as_deref(),
            row.member_id.map(|id| id.to_string()),
        );
        payments
            .entry(row.purchase_id)
            .or_default()
            .push((payer, row.amount_yen));
    }

    let mut burdens = BTreeMap::<Uuid, Vec<(String, i64)>>::new();
    for row in burden_rows {
        burdens
            .entry(row.purchase_id)
            .or_default()
            .push((row.member_id.to_string(), row.amount_yen));
    }

    let purchases = purchases
        .into_iter()
        .map(|row| {
            let burdens_yen = burdens.remove(&row.id).unwrap_or_default();
            let payments_yen = match (row.payer_kind.as_deref(), row.payer_member_id) {
                (Some("MEMBER"), Some(member_id)) => {
                    vec![(Payer::Member(member_id.to_string()), row.amount_yen)]
                }
                (Some("SHARED"), None) => vec![(Payer::Shared, row.amount_yen)],
                (None, None) => payments
                    .remove(&row.id)
                    .filter(|values| {
                        values
                            .iter()
                            .try_fold(0_i64, |sum, (_, amount)| sum.checked_add(*amount))
                            == Some(row.amount_yen)
                    })
                    .unwrap_or_else(|| vec![(Payer::Unknown, row.amount_yen)]),
                _ => vec![(Payer::Unknown, row.amount_yen)],
            };
            let payments_yen = if burdens_yen
                .iter()
                .try_fold(0_i64, |sum, (_, amount)| sum.checked_add(*amount))
                == Some(row.amount_yen)
            {
                payments_yen
            } else {
                vec![(Payer::Unknown, row.amount_yen)]
            };
            (
                row.occurred_at,
                PurchaseExpense {
                    amount_yen: row.amount_yen,
                    burdens_yen,
                    payments_yen,
                },
            )
        })
        .collect::<Vec<_>>();
    let deposits = deposits
        .into_iter()
        .map(|row| {
            (
                row.occurred_at,
                Contribution {
                    member_id: row.member_id.to_string(),
                    amount_yen: row.amount_yen,
                },
            )
        })
        .collect::<Vec<_>>();
    let repayments = repayments
        .into_iter()
        .map(|row| {
            (
                row.occurred_at,
                PersonalSettlement {
                    from_member_id: row.from_member_id.to_string(),
                    to_member_id: row.to_member_id.to_string(),
                    amount_yen: row.amount_yen,
                },
            )
        })
        .collect::<Vec<_>>();

    let current = calculate_actual_settlement(
        this_period(&purchases, &month),
        this_period(&deposits, &month),
        this_period(&repayments, &month),
    )
    .map_err(|error| Error::Preview(format!("{error:?}")))?;
    let cumulative = calculate_actual_settlement(
        purchases
            .into_iter()
            .filter(|(at, _)| *at < cumulative_end)
            .map(|(_, value)| value),
        deposits
            .into_iter()
            .filter(|(at, _)| *at < cumulative_end)
            .map(|(_, value)| value),
        repayments
            .into_iter()
            .filter(|(at, _)| *at < cumulative_end)
            .map(|(_, value)| value),
    )
    .map_err(|error| Error::Preview(format!("{error:?}")))?;
    Ok(ActualsPeriod {
        current,
        cumulative,
        canonical,
    })
}

pub(crate) fn preview_amounts(
    actuals: &ActualsPeriod,
    member_rows: Vec<(Uuid, String, Option<DateTime<Utc>>)>,
) -> Result<Vec<bookkeeping_application::settlement_preview::PreviewAmount>, Error> {
    use bookkeeping_application::settlement_preview::PreviewAmount;
    member_rows
        .into_iter()
        .map(|(id, name, _)| {
            let member_id = id.to_string();
            let current = actuals
                .current
                .members
                .get(&member_id)
                .cloned()
                .unwrap_or_default();
            let cumulative = actuals
                .cumulative
                .members
                .get(&member_id)
                .cloned()
                .unwrap_or_default();
            let carry = current
                .net_yen
                .checked_sub(cumulative.net_yen)
                .ok_or(Error::NumericOutOfRange)?;
            let monthly_adjustment_yen = current
                .cost_share_yen
                .checked_sub(current.settled_yen)
                .and_then(|amount| amount.checked_sub(current.personal_payments_yen.min(0)))
                .ok_or(Error::NumericOutOfRange)?;
            Ok(PreviewAmount {
                member_id,
                member_name: name,
                scheduled_yen: 0,
                paid_yen: current.shared_deposits_yen,
                carry_yen: carry,
                monthly_adjustment_yen,
                advance_credit_yen: current.personal_payments_yen.max(0),
                amount_due_yen: cumulative
                    .net_yen
                    .checked_neg()
                    .ok_or(Error::NumericOutOfRange)?,
            })
        })
        .collect()
}

fn this_period<'a, T: Clone>(
    values: &'a [(DateTime<Utc>, T)],
    month: &'a Range<DateTime<Utc>>,
) -> impl Iterator<Item = T> + 'a {
    values
        .iter()
        .filter(move |(at, _)| month.contains(at))
        .map(|(_, value)| value.clone())
}

fn utc_start(date: NaiveDate) -> Result<DateTime<Utc>, Error> {
    let jst = FixedOffset::east_opt(9 * 3600).ok_or(Error::InvalidDate)?;
    jst.from_local_datetime(&date.and_hms_opt(0, 0, 0).ok_or(Error::InvalidDate)?)
        .single()
        .map(|time| time.with_timezone(&Utc))
        .ok_or(Error::InvalidDate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_legacy_split_payment_with_a_new_expense_and_preserves_actuals_by_month() {
        let this_month = DateTime::<Utc>::from_timestamp(2_000, 0).unwrap();
        let last_month = DateTime::<Utc>::from_timestamp(1_000, 0).unwrap();
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let old = Uuid::from_u128(3);
        let new = Uuid::from_u128(4);
        let next_month = DateTime::<Utc>::from_timestamp(3_000, 0).unwrap();
        let result = assemble(
            this_month..next_month,
            next_month,
            vec![
                PurchaseRow {
                    id: old,
                    occurred_at: last_month,
                    amount_yen: 500,
                    payer_kind: None,
                    payer_member_id: None,
                },
                PurchaseRow {
                    id: new,
                    occurred_at: this_month,
                    amount_yen: 500,
                    payer_kind: Some("MEMBER".into()),
                    payer_member_id: Some(b),
                },
            ],
            vec![
                PaymentRow {
                    purchase_id: old,
                    amount_yen: 450,
                    member_id: Some(a),
                    settlement_policy: None,
                },
                PaymentRow {
                    purchase_id: old,
                    amount_yen: 50,
                    member_id: None,
                    settlement_policy: Some("BALANCE_TO_STANDARD".into()),
                },
                // Canonical payer overrides any historical payment metadata.
                PaymentRow {
                    purchase_id: new,
                    amount_yen: 500,
                    member_id: Some(a),
                    settlement_policy: None,
                },
            ],
            vec![
                BurdenRow {
                    purchase_id: old,
                    member_id: a,
                    amount_yen: 200,
                },
                BurdenRow {
                    purchase_id: old,
                    member_id: b,
                    amount_yen: 300,
                },
                BurdenRow {
                    purchase_id: new,
                    member_id: a,
                    amount_yen: 200,
                },
                BurdenRow {
                    purchase_id: new,
                    member_id: b,
                    amount_yen: 300,
                },
            ],
            vec![ContributionRow {
                direct: false,
                occurred_at: last_month,
                member_id: a,
                amount_yen: 100,
            }],
            Vec::new(),
        )
        .unwrap();
        assert!(result.canonical);
        assert_eq!(result.current.members[&a.to_string()].net_yen, -200);
        assert_eq!(result.current.members[&b.to_string()].net_yen, 200);
        assert_eq!(result.cumulative.members[&a.to_string()].net_yen, 150);
        assert_eq!(result.cumulative.members[&b.to_string()].net_yen, -100);
        assert_eq!(result.cumulative.shared_carry_yen, 50);
    }
}

#[cfg(test)]
mod database_tests {
    use diesel_async::SimpleAsyncConnection;
    use horse_test_infra::{TestPostgres, apply_migrations};

    use super::*;

    #[test]
    fn zero_net_purchase_is_not_dropped_when_assembling_member_balances() {
        let start = DateTime::<Utc>::from_timestamp(1_000, 0).unwrap();
        let end = DateTime::<Utc>::from_timestamp(2_000, 0).unwrap();
        let purchase_id = Uuid::from_u128(3);
        let payer = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let actuals = assemble(
            start..end,
            end,
            vec![PurchaseRow {
                id: purchase_id,
                occurred_at: start,
                amount_yen: 0,
                payer_kind: Some("MEMBER".into()),
                payer_member_id: Some(payer),
            }],
            vec![],
            vec![
                BurdenRow {
                    purchase_id,
                    member_id: payer,
                    amount_yen: 100,
                },
                BurdenRow {
                    purchase_id,
                    member_id: other,
                    amount_yen: -100,
                },
            ],
            vec![],
            vec![],
        )
        .unwrap();
        assert_eq!(actuals.cumulative.members[&payer.to_string()].net_yen, -100);
        assert_eq!(actuals.cumulative.members[&other.to_string()].net_yen, 100);
    }

    #[tokio::test]
    async fn past_corrections_update_live_months_without_changing_snapshots_or_payments() {
        let db = TestPostgres::start().await.unwrap();
        apply_migrations(db.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(db.connection_url())
            .await
            .unwrap();
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            "INSERT INTO households(id, name) VALUES ('00000000-0000-0000-0000-000000000001', 'Household');
             INSERT INTO members(id, oidc_subject, display_name) VALUES
                 ('00000000-0000-0000-0000-000000000010', 'a', 'A'),
                 ('00000000-0000-0000-0000-000000000011', 'b', 'B');
             INSERT INTO household_members(household_id, member_id, role) VALUES
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER'),
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011', 'MEMBER');
             INSERT INTO purchases(id, household_id, occurred_at, status, review_status, created_by, allocation_rule_version) VALUES
                 ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000001',
                  '2026-11-30T14:59:59Z', 'POSTED', 'confirmed', '00000000-0000-0000-0000-000000000010', 1);
             INSERT INTO purchase_payers(purchase_id, household_id, kind, member_id) VALUES
                 ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000001',
                  'MEMBER', '00000000-0000-0000-0000-000000000010');
             INSERT INTO purchase_items(id, household_id, purchase_id, name, amount_yen) VALUES
                 ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000001',
                  '00000000-0000-0000-0000-000000000020', '買い物', 1000);
             INSERT INTO purchase_item_member_allocations(household_id, purchase_id, item_id, member_id, weight, amount_yen) VALUES
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000020',
                  '00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000010', 2, 400),
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000020',
                  '00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000011', 3, 600);
             INSERT INTO accounting_periods(household_id, period_start, status, closed_by, closed_at)
                 SELECT household_id, '2026-11-01', 'CLOSED', created_by, '2026-11-30T15:00:00Z' FROM purchases;
             INSERT INTO settlement_runs(id, household_id, period_start, revision, status, funding_snapshot, actor_id)
                 SELECT '00000000-0000-0000-0000-000000000040', household_id, period_start, 1, 'CLOSED', '{}', closed_by
                 FROM accounting_periods;
             INSERT INTO settlement_run_lines(household_id, settlement_run_id, member_id, member_name,
                   scheduled_yen, paid_yen, carry_yen, monthly_adjustment_yen, advance_credit_yen, amount_due_yen)
                 SELECT household_id, id, actor_id, 'A', 0, 0, 9999, 0, 0, 9999 FROM settlement_runs;
             INSERT INTO shared_deposits(id, household_id, member_id, created_by_member_id, amount_yen, occurred_at, idempotency_key)
                 SELECT '00000000-0000-0000-0000-000000000050', household_id, created_by, created_by,
                        150, '2026-12-01T00:00:00Z', 'deposit' FROM purchases;
             INSERT INTO journals(id, household_id, source_kind, source_id, occurred_at, created_by, idempotency_key)
                 SELECT '00000000-0000-0000-0000-000000000060', household_id, 'TRANSFER',
                        '00000000-0000-0000-0000-000000000061', '2026-12-01T00:00:00Z',
                        '00000000-0000-0000-0000-000000000011', 'transfer' FROM purchases;
             INSERT INTO transfers(id, household_id, journal_id, from_member_id, to_member_id, kind, amount_yen, description, created_by)
                 SELECT source_id, household_id, id, created_by,
                        '00000000-0000-0000-0000-000000000010', 'ADVANCE', 300, '精算', created_by
                 FROM journals;",
        ).await.unwrap();

        let household = Uuid::from_u128(1);
        let a = Uuid::from_u128(0x10).to_string();
        let b = Uuid::from_u128(0x11).to_string();
        let november = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let december = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let january = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let as_of = "2026-12-02T00:00:00Z".parse::<DateTime<Utc>>().unwrap();

        assert!(
            crate::period_lock::is_period_frozen(&mut conn, household, november)
                .await
                .unwrap()
        );
        conn.batch_execute(include_str!(
            "../../../../rust-migrations/20261219150000_keep_accounting_months_editable.sql"
        ))
        .await
        .unwrap();
        assert!(
            !crate::period_lock::is_period_frozen(&mut conn, household, november)
                .await
                .unwrap()
        );

        let before = load_live_actuals(&mut conn, household, november, december, as_of)
            .await
            .unwrap();
        assert_eq!(before.current.members[&a].personal_payments_yen, 1000);
        assert_eq!(before.cumulative.members[&a].net_yen, 450);
        assert_eq!(before.cumulative.members[&b].net_yen, -300);

        conn.batch_execute(
            "INSERT INTO recorded_purchase_adjustments(id, operation_id, household_id, purchase_id, occurred_at,
                   payer_kind, payer_member_id, amount_delta_yen, reason, created_by) VALUES
                 ('00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000032',
                  '00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000020',
                  '2026-11-30T15:00:00Z', 'MEMBER', '00000000-0000-0000-0000-000000000010', -1000,
                  '支払い元の訂正', '00000000-0000-0000-0000-000000000010'),
                 ('00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000032',
                  '00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000020',
                  '2026-11-30T15:00:00Z', 'SHARED', NULL, 1000,
                  '支払い元の訂正', '00000000-0000-0000-0000-000000000010');
             INSERT INTO recorded_purchase_adjustment_member_deltas(household_id, adjustment_id, member_id, amount_delta_yen) VALUES
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000030',
                  '00000000-0000-0000-0000-000000000010', -400),
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000030',
                  '00000000-0000-0000-0000-000000000011', -600),
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000031',
                  '00000000-0000-0000-0000-000000000010', 200),
                 ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000031',
                  '00000000-0000-0000-0000-000000000011', 800);",
        ).await.unwrap();

        let corrected = load_live_actuals(&mut conn, household, november, december, as_of)
            .await
            .unwrap();
        let current_month = load_live_actuals(&mut conn, household, december, january, as_of)
            .await
            .unwrap();
        assert_eq!(corrected.current.members[&a].personal_payments_yen, 0);
        assert_eq!(corrected.current.members[&a].cost_share_yen, 200);
        assert_eq!(corrected.current.members[&b].cost_share_yen, 800);
        assert_eq!(corrected.current.shared_expenses_yen, 1000);
        assert_eq!(current_month.current.shared_deposits_yen, 150);
        assert_eq!(current_month.current.shared_expenses_yen, 0);
        assert_eq!(current_month.current.members[&a].settled_yen, -300);
        assert_eq!(corrected.cumulative, current_month.cumulative);
        assert_eq!(corrected.cumulative.members[&a].net_yen, -350);
        assert_eq!(corrected.cumulative.members[&b].net_yen, -500);
        assert_eq!(corrected.cumulative.shared_carry_yen, -850);

        use crate::schema::public::settlement_run_lines;
        use diesel::QueryDsl;
        let saved = settlement_run_lines::table
            .select(settlement_run_lines::amount_due_yen)
            .first::<i64>(&mut conn)
            .await
            .unwrap();
        assert_eq!(saved, 9999);
    }
}
