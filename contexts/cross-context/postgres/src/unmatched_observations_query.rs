use std::collections::HashMap;

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, JoinOnDsl, QueryDsl, result::Error as DieselError,
};
use diesel_async::RunQueryDsl;
use evidence_postgres::observation_ingestion::{observation_is_ignored, observation_occurred_on};
use uuid::Uuid;

use crate::{PgPool, schema::public};

#[derive(Clone, Debug)]
pub struct ObservationRow {
    pub document_id: Uuid,
    pub source_reference: String,
    pub source_kind: String,
    pub merchant: String,
    pub occurred_at: Option<DateTime<Utc>>,
    pub occurred_on: Option<NaiveDate>,
    pub amount_yen: Option<i64>,
    pub order_id: String,
    pub transaction_id: String,
    pub document_created_at: DateTime<Utc>,
    pub confirmed_purchase_id: Option<Uuid>,
    pub ignored: bool,
}

#[derive(Clone, Debug)]
pub struct ObservationPage {
    pub rows: Vec<ObservationRow>,
    pub total_count: i64,
    pub has_previous_page: bool,
    pub has_next_page: bool,
}

#[derive(Debug)]
pub enum UnmatchedObservationsError {
    Pool(String),
    Database(DieselError),
    HouseholdNotFound,
    InvalidPagination,
    InvalidPeriod,
    InvalidRange,
    MissingCursor,
}

impl From<DieselError> for UnmatchedObservationsError {
    fn from(value: DieselError) -> Self {
        Self::Database(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationCursor {
    pub document_id: Uuid,
    pub source_reference: String,
}

#[derive(Clone, Debug)]
pub struct UnmatchedObservationsQuery<'a> {
    pub actor_id: Uuid,
    pub household_id: Uuid,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub source_kind: Option<&'a str>,
    pub state: Option<&'a str>,
    pub undated_only: bool,
    pub after: Option<ObservationCursor>,
    pub before: Option<ObservationCursor>,
    pub first: Option<i32>,
    pub last: Option<i32>,
}

type ObservationDatabaseRow = (
    Uuid,
    String,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<i64>,
    String,
    String,
    DateTime<Utc>,
    bool,
    Option<NaiveDate>,
);

pub async fn unmatched_observations(
    pool: &PgPool,
    query: UnmatchedObservationsQuery<'_>,
) -> Result<ObservationPage, UnmatchedObservationsError> {
    let UnmatchedObservationsQuery {
        actor_id,
        household_id,
        from,
        to,
        source_kind,
        state,
        undated_only,
        after,
        before,
        first,
        last,
    } = query;
    if !crate::household_access::is_active_member(pool, household_id, actor_id)
        .await
        .map_err(|e| match e {
            crate::household_access::HouseholdAccessError::Pool(message) => {
                UnmatchedObservationsError::Pool(message)
            }
            crate::household_access::HouseholdAccessError::Database(error) => {
                UnmatchedObservationsError::Database(error)
            }
        })?
    {
        return Err(UnmatchedObservationsError::HouseholdNotFound);
    }
    let (size, backward) = page_size(first, last)?;
    let from = period_start(from)?;
    let to = period_end(to)?;
    if from.zip(to).is_some_and(|(from, to)| to < from) {
        return Err(UnmatchedObservationsError::InvalidRange);
    }
    let mut conn = pool
        .get()
        .await
        .map_err(|e| UnmatchedObservationsError::Pool(e.to_string()))?;
    use public::{
        source_confirmations as confirmations, source_documents as documents,
        source_observations as observations,
    };

    let mut query = observations::table
        .inner_join(documents::table.on(documents::id.eq(observations::source_document_id)))
        .filter(observations::household_id.eq(household_id))
        .filter(documents::household_id.eq(household_id))
        .into_boxed();
    if let Some(kind) = source_kind {
        query = query.filter(observations::source_kind.eq(kind.to_ascii_lowercase()));
    }
    if let Some(from) = from {
        let from_day = from
            .with_timezone(&horse_postgres_common::TOKYO_OFFSET)
            .date_naive();
        query = query.filter(
            observations::occurred_at
                .ge(from)
                .or(observations::occurred_at
                    .is_null()
                    .and(observation_occurred_on().ge(from_day))),
        );
    }
    if let Some(to) = to {
        let to_day = to
            .with_timezone(&horse_postgres_common::TOKYO_OFFSET)
            .date_naive();
        query = query.filter(
            observations::occurred_at
                .lt(to)
                .or(observations::occurred_at
                    .is_null()
                    .and(observation_occurred_on().lt(to_day))),
        );
    }
    if undated_only {
        query = query.filter(
            observations::occurred_at
                .is_null()
                .and(observation_occurred_on().is_null()),
        );
    }
    let active_confirmations = confirmations::table
        .filter(confirmations::household_id.eq(household_id))
        .filter(confirmations::status.eq("confirmed"))
        .filter(confirmations::source_document_id.eq(observations::source_document_id))
        .filter(confirmations::source_reference.eq(observations::source_reference));
    match state {
        Some("CONFIRMED") => {
            query = query.filter(diesel::dsl::exists(
                active_confirmations.filter(
                    confirmations::purchase_id
                        .is_not_null()
                        .or(confirmations::correction_id.is_not_null()),
                ),
            ))
        }
        Some("UNMATCHED") => {
            query = query
                .filter(diesel::dsl::not(diesel::dsl::exists(active_confirmations)))
                .filter(diesel::dsl::not(observation_is_ignored()));
        }
        Some(_) => return Err(UnmatchedObservationsError::InvalidRange),
        None => (),
    }
    let mut all = query
        .select((
            observations::source_document_id,
            observations::source_reference,
            observations::source_kind,
            observations::merchant,
            observations::occurred_at,
            observations::amount_yen,
            observations::external_order_id,
            observations::external_transaction_id,
            documents::created_at,
            observation_is_ignored(),
            observation_occurred_on(),
        ))
        .load::<ObservationDatabaseRow>(&mut *conn)
        .await?;
    let total_count = i64::try_from(all.len()).unwrap_or(i64::MAX);
    all.sort_by(|a, b| {
        b.8.cmp(&a.8)
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| ordinal_cmp(row_ordinal(&a.1), row_ordinal(&b.1)))
            .then_with(|| a.1.cmp(&b.1))
    });
    let cursor_position = |cursor: &ObservationCursor, rows: &[ObservationDatabaseRow]| {
        rows.iter()
            .position(|row| row.0 == cursor.document_id && row.1 == cursor.source_reference)
    };
    let start = match after.as_ref() {
        Some(c) => cursor_position(c, &all).ok_or(UnmatchedObservationsError::MissingCursor)? + 1,
        None => 0,
    };
    let end = match before.as_ref() {
        Some(c) => cursor_position(c, &all).ok_or(UnmatchedObservationsError::MissingCursor)?,
        None => all.len(),
    };
    if start > end {
        return Err(UnmatchedObservationsError::InvalidRange);
    }
    let (page_start, page_end) = if backward {
        (start.max(end.saturating_sub(size)), end)
    } else {
        (start, end.min(start.saturating_add(size)))
    };
    let selected = &all[page_start..page_end];
    // 行ごとに確認と訂正を引くとクエリ数がページ件数に比例するため、ページ内の対象をまとめて取得してから行へ割り当てる。
    let document_ids = selected.iter().map(|item| item.0).collect::<Vec<_>>();
    let source_references = selected
        .iter()
        .map(|item| item.1.clone())
        .collect::<Vec<_>>();
    let confirmation_rows = if selected.is_empty() {
        Vec::new()
    } else {
        confirmations::table
            .filter(confirmations::household_id.eq(household_id))
            .filter(confirmations::status.eq("confirmed"))
            .filter(confirmations::source_document_id.eq_any(&document_ids))
            .filter(confirmations::source_reference.eq_any(&source_references))
            .select((
                confirmations::source_document_id,
                confirmations::source_reference,
                confirmations::purchase_id,
                confirmations::correction_id,
            ))
            .load::<(Uuid, String, Option<Uuid>, Option<Uuid>)>(&mut *conn)
            .await?
    };
    let confirmations_by_source = confirmation_rows
        .into_iter()
        .map(
            |(document_id, source_reference, purchase_id, correction_id)| {
                (
                    (document_id, source_reference),
                    (purchase_id, correction_id),
                )
            },
        )
        .collect::<HashMap<_, _>>();
    let correction_ids = confirmations_by_source
        .values()
        .filter_map(|(_, correction_id)| *correction_id)
        .collect::<Vec<_>>();
    let purchase_id_by_correction = if correction_ids.is_empty() {
        HashMap::new()
    } else {
        public::purchase_corrections::table
            .filter(public::purchase_corrections::id.eq_any(&correction_ids))
            .filter(public::purchase_corrections::household_id.eq(household_id))
            .select((
                public::purchase_corrections::id,
                public::purchase_corrections::purchase_id,
            ))
            .load::<(Uuid, Uuid)>(&mut *conn)
            .await?
            .into_iter()
            .collect::<HashMap<_, _>>()
    };
    let mut rows = Vec::with_capacity(selected.len());
    for item in selected {
        let confirmation = confirmations_by_source.get(&(item.0, item.1.clone()));
        let purchase_id = if let Some((Some(purchase_id), _)) = confirmation {
            Some(*purchase_id)
        } else if let Some((_, Some(correction_id))) = confirmation {
            purchase_id_by_correction.get(correction_id).copied()
        } else {
            None
        };
        rows.push(ObservationRow {
            document_id: item.0,
            source_reference: item.1.clone(),
            source_kind: item.2.clone(),
            merchant: item.3.clone(),
            occurred_at: item.4,
            occurred_on: item.10,
            amount_yen: item.5,
            order_id: item.6.clone(),
            transaction_id: item.7.clone(),
            document_created_at: item.8,
            confirmed_purchase_id: purchase_id,
            ignored: item.9,
        });
    }
    Ok(ObservationPage {
        rows,
        total_count,
        has_previous_page: page_start > 0,
        has_next_page: page_end < all.len(),
    })
}

fn page_size(
    first: Option<i32>,
    last: Option<i32>,
) -> Result<(usize, bool), UnmatchedObservationsError> {
    if first.is_some() && last.is_some() {
        return Err(UnmatchedObservationsError::InvalidPagination);
    }
    let size = first.or(last).unwrap_or(50);
    if !(1..=100).contains(&size) {
        return Err(UnmatchedObservationsError::InvalidPagination);
    }
    Ok((size as usize, last.is_some()))
}
fn period_start(value: Option<&str>) -> Result<Option<DateTime<Utc>>, UnmatchedObservationsError> {
    value
        .map(|v| tokyo_month_start(parse_period(v)?))
        .transpose()
}
fn period_end(value: Option<&str>) -> Result<Option<DateTime<Utc>>, UnmatchedObservationsError> {
    value
        .map(|v| {
            let date = parse_period(v)?;
            let (year, month) = if date.month() == 12 {
                (date.year() + 1, 1)
            } else {
                (date.year(), date.month() + 1)
            };
            let next = NaiveDate::from_ymd_opt(year, month, 1)
                .ok_or(UnmatchedObservationsError::InvalidPeriod)?;
            tokyo_month_start(next)
        })
        .transpose()
}

fn tokyo_month_start(date: NaiveDate) -> Result<DateTime<Utc>, UnmatchedObservationsError> {
    let tokyo = horse_postgres_common::TOKYO_OFFSET;
    let local = date
        .and_hms_opt(0, 0, 0)
        .ok_or(UnmatchedObservationsError::InvalidPeriod)?;
    tokyo
        .from_local_datetime(&local)
        .single()
        .map(|date| date.with_timezone(&Utc))
        .ok_or(UnmatchedObservationsError::InvalidPeriod)
}
fn parse_period(value: &str) -> Result<NaiveDate, UnmatchedObservationsError> {
    if value.len() != 7 || value.as_bytes()[4] != b'-' {
        return Err(UnmatchedObservationsError::InvalidPeriod);
    }
    NaiveDate::parse_from_str(&format!("{value}-01"), "%Y-%m-%d")
        .map_err(|_| UnmatchedObservationsError::InvalidPeriod)
}
fn row_ordinal(value: &str) -> Option<u64> {
    value.strip_prefix("row:")?.parse().ok()
}
fn ordinal_cmp(left: Option<u64>, right: Option<u64>) -> std::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::{period_end, period_start};

    #[test]
    fn period_bounds_follow_japan_calendar_months() {
        assert_eq!(
            period_start(Some("2026-10")).unwrap().unwrap().to_rfc3339(),
            "2026-09-30T15:00:00+00:00"
        );
        assert_eq!(
            period_end(Some("2026-10")).unwrap().unwrap().to_rfc3339(),
            "2026-10-31T15:00:00+00:00"
        );
    }
}
