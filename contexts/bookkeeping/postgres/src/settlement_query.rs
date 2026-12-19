use std::collections::{BTreeMap, BTreeSet};

use bookkeeping_application::settlement_preview::PreviewAmount;
use bookkeeping_application::settlement_query::{
    GetSettlementQuery, PendingSettlementQueryPreview, SettlementActuals, SettlementEvidence,
    SettlementQueryError, SettlementQueryLine, SettlementQueryResult, distinct_queries,
    validate_queries,
};
use bookkeeping_domain::review::ReviewStatus;
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{PgPool, schema::public};

#[derive(Debug)]
pub enum SettlementQueryPersistenceError {
    Pool(String),
    Database(diesel::result::Error),
    InvalidQuery(SettlementQueryError),
    InvalidUuid,
    InvalidDate,
    NumericOutOfRange,
    Preview(String),
}

impl From<diesel::result::Error> for SettlementQueryPersistenceError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn live_outstanding(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    as_of: DateTime<Utc>,
) -> Result<
    bookkeeping_application::actual_settlement::ActualSettlement,
    SettlementQueryPersistenceError,
> {
    crate::actual_settlement::load_live_outstanding(conn, household_id, as_of).await
}

pub async fn get_many(
    pool: &PgPool,
    queries: &[GetSettlementQuery],
    policy: &mut impl super::settlement_preview::PolicySettlementData,
) -> Result<Vec<SettlementQueryResult>, SettlementQueryPersistenceError> {
    validate_queries(queries).map_err(SettlementQueryPersistenceError::InvalidQuery)?;
    if queries.is_empty() {
        return Ok(Vec::new());
    }
    let unique = distinct_queries(queries);
    let mut household_ids = BTreeSet::new();
    let mut starts = BTreeMap::new();
    for query in &unique {
        let id = Uuid::parse_str(&query.household_id)
            .map_err(|_| SettlementQueryPersistenceError::InvalidUuid)?;
        household_ids.insert(id);
        starts.insert((id, query.period.clone()), period_start(&query.period)?);
    }
    let ids = household_ids.into_iter().collect::<Vec<_>>();
    let min_start = starts
        .values()
        .copied()
        .min()
        .ok_or(SettlementQueryPersistenceError::InvalidDate)?;
    let max_end = starts
        .values()
        .copied()
        .map(next_month)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .max()
        .ok_or(SettlementQueryPersistenceError::InvalidDate)?;
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| SettlementQueryPersistenceError::Pool(error.to_string()))?;
    pooled
        .build_transaction()
        .repeatable_read()
        .read_only()
        .run(async |conn| {
            let as_of = Utc::now();
            let mut evidence = load_evidence(conn, &ids, &starts, min_start, max_end).await?;
            let mut unique_results = BTreeMap::new();
            for query in &unique {
                let household = Uuid::parse_str(&query.household_id)
                    .map_err(|_| SettlementQueryPersistenceError::InvalidUuid)?;
                let key = (household, query.period.clone());
                let all_evidence = evidence.remove(&key).unwrap_or_default();
                let confirmed_evidence = evidence_for_view(&all_evidence, false);
                let start = starts[&key];
                let actuals = crate::actual_settlement::load_live_actuals(
                    conn,
                    household,
                    start,
                    next_month(start)?,
                    as_of,
                )
                .await?;
                let member_rows = policy
                    .household_members_for_settlement(conn, household)
                    .await?;
                let live_lines = preview_lines(crate::actual_settlement::preview_amounts(
                    &actuals,
                    member_rows.clone(),
                )?);
                let member_names = member_rows
                    .into_iter()
                    .map(|(id, name, _)| (id.to_string(), name))
                    .collect();
                let pending_rows = crate::pending_settlement::pending_rows(
                    conn,
                    household,
                    &crate::pending_settlement::PendingFilters::default(),
                    Some(as_of),
                )
                .await?;
                let pending = crate::pending_settlement::pending_totals(&pending_rows)?;
                let actuals = SettlementActuals {
                    current: actuals.current,
                    cumulative: actuals.cumulative,
                    member_names,
                    pending_unknown_payer_yen: pending.unknown,
                };
                let difference_yen_by_member = pending
                    .known
                    .members
                    .iter()
                    .map(|(id, amounts)| {
                        let due = amounts
                            .net_yen
                            .checked_neg()
                            .ok_or(SettlementQueryPersistenceError::NumericOutOfRange)?;
                        Ok((id.clone(), due))
                    })
                    .collect::<Result<BTreeMap<_, _>, SettlementQueryPersistenceError>>()?;
                let mut pending_lines = live_lines.clone();
                for line in &mut pending_lines {
                    if let Some(difference) = difference_yen_by_member.get(&line.member_id) {
                        line.amount_due_yen = line
                            .amount_due_yen
                            .checked_add(*difference)
                            .ok_or(SettlementQueryPersistenceError::NumericOutOfRange)?;
                    }
                }
                let result = SettlementQueryResult {
                    household_id: query.household_id.clone(),
                    period: query.period.clone(),
                    status: "OPEN".into(),
                    revision: 0,
                    created_at_micros: None,
                    lines: live_lines,
                    evidence: confirmed_evidence,
                    actuals,
                    pending_preview: Some(PendingSettlementQueryPreview {
                        lines: pending_lines,
                        evidence: evidence_for_view(&all_evidence, true),
                        difference_yen_by_member,
                    }),
                };
                unique_results.insert(key, result);
            }
            queries
                .iter()
                .map(|query| {
                    let household = Uuid::parse_str(&query.household_id)
                        .map_err(|_| SettlementQueryPersistenceError::InvalidUuid)?;
                    unique_results
                        .get(&(household, query.period.clone()))
                        .cloned()
                        .ok_or(SettlementQueryPersistenceError::InvalidDate)
                })
                .collect()
        })
        .await
}

fn preview_lines(lines: Vec<PreviewAmount>) -> Vec<SettlementQueryLine> {
    lines
        .into_iter()
        .map(|line| SettlementQueryLine {
            member_id: line.member_id,
            member_name: line.member_name,
            scheduled_yen: line.scheduled_yen,
            paid_yen: line.paid_yen,
            carry_yen: line.carry_yen,
            monthly_adjustment_yen: line.monthly_adjustment_yen,
            advance_credit_yen: line.advance_credit_yen,
            amount_due_yen: line.amount_due_yen,
        })
        .collect()
}

struct LoadedEvidence {
    line: SettlementEvidence,
    pending: bool,
}

type EvidenceByPeriod = BTreeMap<(Uuid, String), Vec<LoadedEvidence>>;

fn evidence_for_view(
    evidence: &[LoadedEvidence],
    include_pending: bool,
) -> Vec<SettlementEvidence> {
    evidence
        .iter()
        .filter(|entry| include_pending || !entry.pending)
        .map(|entry| entry.line.clone())
        .collect()
}

async fn load_evidence(
    conn: &mut diesel_async::AsyncPgConnection,
    households: &[Uuid],
    starts: &BTreeMap<(Uuid, String), NaiveDate>,
    min_start: NaiveDate,
    max_end: NaiveDate,
) -> Result<EvidenceByPeriod, SettlementQueryPersistenceError> {
    use public::funding_obligations::dsl as obligations;
    use public::ledger_entries::dsl as ledger;
    use public::purchase_items::dsl as items;
    use public::purchase_member_burdens::dsl as burdens;
    use public::purchases::dsl as purchases;
    use public::settlement_adjustments::dsl as adjustments;
    use public::transfers::dsl as transfers;

    let mut result = EvidenceByPeriod::new();
    let obligation_rows = obligations::funding_obligations
        .filter(obligations::household_id.eq_any(households))
        .filter(obligations::period_start.ge(min_start))
        .filter(obligations::period_start.lt(max_end))
        .select((
            obligations::household_id,
            obligations::period_start,
            obligations::member_id,
            obligations::id,
            obligations::amount_yen,
        ))
        .load::<(Uuid, NaiveDate, Uuid, Uuid, i64)>(conn)
        .await?;
    for (household, date, member, id, amount) in obligation_rows {
        if amount > 0 {
            push_evidence(
                &mut result,
                (household, period_string(date)),
                SettlementEvidence {
                    member_id: member.to_string(),
                    kind: "SCHEDULED".into(),
                    label: "確定済み入金予定".into(),
                    amount_yen: amount,
                    source_id: id.to_string(),
                    purchase_id: None,
                    occurred_at_micros: None,
                },
            );
        }
    }
    let adjustment_rows = adjustments::settlement_adjustments
        .filter(adjustments::household_id.eq_any(households))
        .filter(adjustments::period_start.ge(min_start))
        .filter(adjustments::period_start.lt(max_end))
        .select((
            adjustments::household_id,
            adjustments::period_start,
            adjustments::member_id,
            adjustments::source_kind,
            adjustments::source_id,
            adjustments::amount_yen,
            adjustments::created_at,
        ))
        .load::<(Uuid, NaiveDate, Uuid, String, Uuid, i64, DateTime<Utc>)>(conn)
        .await?;
    for (household, date, member, kind, source, amount, created) in adjustment_rows {
        push_evidence(
            &mut result,
            (household, period_string(date)),
            SettlementEvidence {
                member_id: member.to_string(),
                kind: "ADJUSTMENT".into(),
                label: kind,
                amount_yen: amount,
                source_id: source.to_string(),
                purchase_id: None,
                occurred_at_micros: Some(created.timestamp_micros()),
            },
        );
    }
    let ledger_rows = ledger::ledger_entries
        .filter(ledger::household_id.eq_any(households))
        .filter(ledger::occurred_at.ge(utc_start(min_start)?))
        .filter(ledger::occurred_at.lt(utc_start(max_end)?))
        .filter(ledger::source_kind.eq_any(vec![
            bookkeeping_domain::JournalSourceKind::Funding.as_str(),
            bookkeeping_domain::JournalSourceKind::Transfer.as_str(),
        ]))
        .select((
            ledger::id,
            ledger::journal_id,
            ledger::household_id,
            ledger::source_kind,
            ledger::occurred_at,
            ledger::description,
            ledger::amount_yen,
            ledger::from_member_id,
        ))
        .load::<(
            Uuid,
            Uuid,
            Uuid,
            String,
            DateTime<Utc>,
            String,
            i64,
            Option<Uuid>,
        )>(conn)
        .await?;
    let transfer_entries = ledger_rows
        .iter()
        .filter(|row| row.3 == bookkeeping_domain::JournalSourceKind::Transfer.as_str())
        .map(|row| row.1)
        .collect::<Vec<_>>();
    for (id, _, household, kind, occurred, description, amount, member) in &ledger_rows {
        if kind == bookkeeping_domain::JournalSourceKind::Funding.as_str()
            && let Some(member) = member
        {
            for ((target, period), start) in starts {
                if *target == *household && accounting_period_start(*occurred) == *start {
                    push_evidence(
                        &mut result,
                        (*target, period.clone()),
                        SettlementEvidence {
                            member_id: member.to_string(),
                            kind: "PAID".into(),
                            label: description.clone(),
                            amount_yen: *amount,
                            source_id: id.to_string(),
                            purchase_id: None,
                            occurred_at_micros: Some(occurred.timestamp_micros()),
                        },
                    );
                }
            }
        }
    }
    if !transfer_entries.is_empty() {
        let rows = transfers::transfers
            .filter(transfers::journal_id.eq_any(&transfer_entries))
            .filter(transfers::kind.eq("ADVANCE"))
            .select((
                transfers::household_id,
                transfers::journal_id,
                transfers::id,
                transfers::to_member_id,
                transfers::amount_yen,
                transfers::description,
            ))
            .load::<(Uuid, Uuid, Uuid, Uuid, i64, String)>(conn)
            .await?;
        for (household, journal, id, member, amount, description) in rows {
            if let Some((_, _, _, _, occurred, ..)) =
                ledger_rows.iter().find(|row| row.1 == journal)
            {
                for ((target, period), start) in starts {
                    if *target == household && accounting_period_start(*occurred) == *start {
                        push_evidence(
                            &mut result,
                            (*target, period.clone()),
                            SettlementEvidence {
                                member_id: member.to_string(),
                                kind: "ADVANCE".into(),
                                label: description.clone(),
                                amount_yen: amount,
                                source_id: id.to_string(),
                                purchase_id: None,
                                occurred_at_micros: Some(occurred.timestamp_micros()),
                            },
                        );
                    }
                }
            }
        }
    }
    let purchase_rows = purchases::purchases
        .filter(purchases::household_id.eq_any(households))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq_any([
            ReviewStatus::Confirmed.as_str(),
            ReviewStatus::Pending.as_str(),
        ]))
        .filter(purchases::occurred_at.ge(utc_start(min_start)?))
        .filter(purchases::occurred_at.lt(utc_start(max_end)?))
        .select((
            purchases::id,
            purchases::household_id,
            purchases::occurred_at,
            purchases::merchant,
            purchases::review_status,
        ))
        .load::<(Uuid, Uuid, DateTime<Utc>, String, String)>(conn)
        .await?;
    let purchase_ids = purchase_rows.iter().map(|row| row.0).collect::<Vec<_>>();
    if !purchase_ids.is_empty() {
        let item_rows = items::purchase_items
            .filter(items::purchase_id.eq_any(&purchase_ids))
            .select((items::id, items::purchase_id, items::name))
            .load::<(Uuid, Uuid, String)>(conn)
            .await?;
        let item_map = item_rows
            .iter()
            .map(|row| (row.0, row))
            .collect::<BTreeMap<_, _>>();
        let burden_rows = burdens::purchase_member_burdens
            .filter(burdens::purchase_id.eq_any(&purchase_ids))
            .select((
                burdens::purchase_id,
                burdens::item_id,
                burdens::member_id,
                burdens::amount_yen,
            ))
            .load::<(Uuid, Uuid, Uuid, i64)>(conn)
            .await?;
        for (purchase_id, household, occurred, merchant, review_status) in purchase_rows {
            let period = period_string(accounting_period_start(occurred));
            let key = (household, period);
            if !starts.contains_key(&key) {
                continue;
            }
            let mut totals = BTreeMap::<(Uuid, Uuid), i64>::new();
            for (purchase, item, member, amount) in &burden_rows {
                if *purchase == purchase_id {
                    let total = totals.entry((*item, *member)).or_default();
                    *total = total
                        .checked_add(*amount)
                        .ok_or(SettlementQueryPersistenceError::NumericOutOfRange)?;
                }
            }
            for ((item_id, member), amount) in totals {
                if let Some(item) = item_map.get(&item_id) {
                    result.entry(key.clone()).or_default().push(LoadedEvidence {
                        line: SettlementEvidence {
                            member_id: member.to_string(),
                            kind: "PURCHASE".into(),
                            label: format!("{merchant}・{}", item.2),
                            amount_yen: amount,
                            source_id: item_id.to_string(),
                            purchase_id: Some(purchase_id.to_string()),
                            occurred_at_micros: Some(occurred.timestamp_micros()),
                        },
                        pending: review_status == ReviewStatus::Pending.as_str(),
                    });
                }
            }
        }
    }
    for values in result.values_mut() {
        values.sort_by(|left, right| {
            let (left, right) = (&left.line, &right.line);
            (
                &left.member_id,
                &left.kind,
                left.occurred_at_micros,
                &left.source_id,
            )
                .cmp(&(
                    &right.member_id,
                    &right.kind,
                    right.occurred_at_micros,
                    &right.source_id,
                ))
        });
    }
    Ok(result)
}

fn push_evidence(result: &mut EvidenceByPeriod, key: (Uuid, String), item: SettlementEvidence) {
    result.entry(key).or_default().push(LoadedEvidence {
        line: item,
        pending: false,
    });
}

fn period_start(period: &str) -> Result<NaiveDate, SettlementQueryPersistenceError> {
    let (year, month) = period
        .split_once('-')
        .ok_or(SettlementQueryPersistenceError::InvalidDate)?;
    NaiveDate::from_ymd_opt(
        year.parse()
            .map_err(|_| SettlementQueryPersistenceError::InvalidDate)?,
        month
            .parse()
            .map_err(|_| SettlementQueryPersistenceError::InvalidDate)?,
        1,
    )
    .ok_or(SettlementQueryPersistenceError::InvalidDate)
}

fn period_string(date: NaiveDate) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}
fn next_month(date: NaiveDate) -> Result<NaiveDate, SettlementQueryPersistenceError> {
    if date.month() == 12 {
        date.with_year(date.year() + 1)
            .and_then(|date| date.with_month(1))
    } else {
        date.with_month(date.month() + 1)
    }
    .ok_or(SettlementQueryPersistenceError::InvalidDate)
}
fn utc_start(date: NaiveDate) -> Result<DateTime<Utc>, SettlementQueryPersistenceError> {
    Ok(Utc
        .from_local_datetime(
            &date
                .and_hms_opt(0, 0, 0)
                .ok_or(SettlementQueryPersistenceError::InvalidDate)?,
        )
        .single()
        .ok_or(SettlementQueryPersistenceError::InvalidDate)?
        - chrono::Duration::hours(9))
}
fn accounting_period_start(instant: DateTime<Utc>) -> NaiveDate {
    (instant + chrono::Duration::hours(9))
        .date_naive()
        .with_day(1)
        .expect("first day of a month exists")
}

#[cfg(test)]
mod tests {
    use super::accounting_period_start;
    use chrono::{NaiveDate, TimeZone, Utc};

    #[test]
    fn evidence_period_uses_japan_month_boundary() {
        let before = Utc
            .with_ymd_and_hms(2026, 9, 30, 14, 59, 59)
            .single()
            .unwrap();
        let boundary = Utc
            .with_ymd_and_hms(2026, 9, 30, 15, 0, 0)
            .single()
            .unwrap();

        assert_eq!(
            accounting_period_start(before),
            NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
        );
        assert_eq!(
            accounting_period_start(boundary),
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()
        );
    }
}
