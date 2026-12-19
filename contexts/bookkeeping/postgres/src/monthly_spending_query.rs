use bookkeeping_domain::review::ReviewStatus;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use diesel::{ExpressionMethods, JoinOnDsl, QueryDsl};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use crate::{PgPool, schema::public};
use bookkeeping_application::monthly_spending_query::{
    MonthlyCategorySpendingProjection, MonthlyMemberSpendingProjection,
    MonthlyMemberSpendingReportProjection, MonthlySpendingQuery, MonthlySpendingQueryError,
};

pub struct PostgresMonthlySpendingQuery {
    pool: PgPool,
}

impl PostgresMonthlySpendingQuery {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl MonthlySpendingQuery for PostgresMonthlySpendingQuery {
    fn monthly_category_spending<'a>(
        &'a self,
        actor_id: Uuid,
        household_id: Uuid,
        from: &'a str,
        to: &'a str,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        Vec<MonthlyCategorySpendingProjection>,
                        MonthlySpendingQueryError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            monthly_category_spending(&self.pool, actor_id, household_id, from, to).await
        })
    }
    fn monthly_member_spending<'a>(
        &'a self,
        actor_id: Uuid,
        household_id: Uuid,
        from: &'a str,
        to: &'a str,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        MonthlyMemberSpendingReportProjection,
                        MonthlySpendingQueryError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            monthly_member_spending(&self.pool, actor_id, household_id, from, to).await
        })
    }
}

type PurchaseFact = (DateTime<Utc>, Option<Uuid>, i64);
type MemberFact = (DateTime<Utc>, Uuid, i64);

pub async fn monthly_category_spending(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<MonthlyCategorySpendingProjection>, MonthlySpendingQueryError> {
    let (start, end) = period_range(from, to)?;
    let mut conn = pool
        .get()
        .await
        .map_err(|error| MonthlySpendingQueryError::Infrastructure(error.to_string()))?;
    require_member(&mut conn, actor_id, household_id).await?;

    use public::{
        categories, purchase_corrections, purchase_items, purchases,
        recorded_purchase_adjustments as adjustments,
    };
    let items = purchase_items::table
        .inner_join(purchases::table.on(purchases::id.eq(purchase_items::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .select((
            purchases::occurred_at,
            purchase_items::category_id,
            purchase_items::amount_yen,
        ))
        .load::<PurchaseFact>(&mut conn)
        .await
        .map_err(infrastructure)?;
    let corrections = purchase_corrections::table
        .inner_join(purchases::table.on(purchases::id.eq(purchase_corrections::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .select((
            purchases::occurred_at,
            purchase_corrections::item_id,
            purchase_corrections::amount_delta_yen,
        ))
        .load::<(DateTime<Utc>, Option<Uuid>, i64)>(&mut conn)
        .await
        .map_err(infrastructure)?;

    let recorded_adjustments = adjustments::table
        .inner_join(purchases::table.on(purchases::id.eq(adjustments::purchase_id)))
        .filter(adjustments::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .select((
            purchases::occurred_at,
            adjustments::purchase_id,
            adjustments::amount_delta_yen,
        ))
        .load::<(DateTime<Utc>, Uuid, i64)>(&mut conn)
        .await
        .map_err(infrastructure)?;
    let recorded_categories = if recorded_adjustments.is_empty() {
        BTreeMap::new()
    } else {
        let purchase_ids = recorded_adjustments
            .iter()
            .map(|(_, purchase_id, _)| *purchase_id)
            .collect::<BTreeSet<_>>();
        purchase_items::table
            .filter(purchase_items::household_id.eq(household_id))
            .filter(purchase_items::purchase_id.eq_any(purchase_ids))
            .select((purchase_items::purchase_id, purchase_items::category_id))
            .distinct()
            .load::<(Uuid, Option<Uuid>)>(&mut conn)
            .await
            .map_err(infrastructure)?
            .into_iter()
            .fold(BTreeMap::new(), |mut categories, (purchase, category)| {
                categories
                    .entry(purchase)
                    .and_modify(|value| {
                        if *value != category {
                            *value = None;
                        }
                    })
                    .or_insert(category);
                categories
            })
    };

    let corrected_item_ids = corrections
        .iter()
        .filter_map(|(_, item_id, _)| *item_id)
        .collect::<BTreeSet<_>>();
    let corrected_categories = if corrected_item_ids.is_empty() {
        BTreeMap::new()
    } else {
        purchase_items::table
            .filter(purchase_items::household_id.eq(household_id))
            .filter(purchase_items::id.eq_any(corrected_item_ids))
            .select((purchase_items::id, purchase_items::category_id))
            .load::<(Uuid, Option<Uuid>)>(&mut conn)
            .await
            .map_err(infrastructure)?
            .into_iter()
            .collect::<BTreeMap<_, _>>()
    };
    let mut totals = BTreeMap::<(String, Option<Uuid>), i64>::new();
    for (occurred_at, category_id, amount) in items {
        add_amount(
            &mut totals,
            (period_string(occurred_at), category_id),
            amount,
        )?;
    }
    for (occurred_at, item_id, amount) in corrections {
        let category_id = item_id.and_then(|id| corrected_categories.get(&id).copied().flatten());
        add_amount(
            &mut totals,
            (period_string(occurred_at), category_id),
            amount,
        )?;
    }
    for (occurred_at, purchase_id, amount) in recorded_adjustments {
        let category_id = recorded_categories.get(&purchase_id).copied().flatten();
        add_amount(
            &mut totals,
            (period_string(occurred_at), category_id),
            amount,
        )?;
    }
    let category_ids = totals
        .keys()
        .filter_map(|(_, id)| *id)
        .collect::<BTreeSet<_>>();
    let names = if category_ids.is_empty() {
        BTreeMap::new()
    } else {
        categories::table
            .filter(categories::household_id.eq(household_id))
            .filter(categories::id.eq_any(category_ids))
            .select((categories::id, categories::name))
            .load::<(Uuid, String)>(&mut conn)
            .await
            .map_err(infrastructure)?
            .into_iter()
            .collect::<BTreeMap<_, _>>()
    };
    Ok(totals
        .into_iter()
        .map(
            |((period, category_id), amount_yen)| MonthlyCategorySpendingProjection {
                period,
                category_name: category_id.and_then(|id| names.get(&id).cloned()),
                category_id,
                amount_yen,
            },
        )
        .collect())
}

pub async fn monthly_member_spending(
    pool: &PgPool,
    actor_id: Uuid,
    household_id: Uuid,
    from: &str,
    to: &str,
) -> Result<MonthlyMemberSpendingReportProjection, MonthlySpendingQueryError> {
    let (start, end) = period_range(from, to)?;
    let mut conn = pool
        .get()
        .await
        .map_err(|error| MonthlySpendingQueryError::Infrastructure(error.to_string()))?;
    require_member(&mut conn, actor_id, household_id).await?;

    use public::{
        correction_member_burdens, purchase_corrections, purchase_item_member_allocations,
        purchase_member_burdens, purchases,
        recorded_purchase_adjustment_member_deltas as member_deltas,
        recorded_purchase_adjustments as adjustments,
    };
    let burdens = purchase_member_burdens::table
        .inner_join(purchases::table.on(purchases::id.eq(purchase_member_burdens::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .filter(purchase_member_burdens::household_id.eq(household_id))
        .select((
            purchases::occurred_at,
            purchase_member_burdens::member_id,
            purchase_member_burdens::amount_yen,
        ))
        .load::<MemberFact>(&mut conn)
        .await
        .map_err(infrastructure)?;
    let recorded_burdens = purchase_item_member_allocations::table
        .inner_join(
            purchases::table.on(purchases::id.eq(purchase_item_member_allocations::purchase_id)),
        )
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .filter(purchase_item_member_allocations::household_id.eq(household_id))
        .select((
            purchases::occurred_at,
            purchase_item_member_allocations::member_id,
            purchase_item_member_allocations::amount_yen,
        ))
        .load::<MemberFact>(&mut conn)
        .await
        .map_err(infrastructure)?;
    let correction_burdens = correction_member_burdens::table
        .inner_join(
            purchase_corrections::table
                .on(purchase_corrections::id.eq(correction_member_burdens::correction_id)),
        )
        .inner_join(purchases::table.on(purchases::id.eq(purchase_corrections::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .filter(correction_member_burdens::household_id.eq(household_id))
        .select((
            purchases::occurred_at,
            correction_member_burdens::member_id,
            correction_member_burdens::amount_delta_yen,
        ))
        .load::<MemberFact>(&mut conn)
        .await
        .map_err(infrastructure)?;

    let recorded_deltas = member_deltas::table
        .inner_join(adjustments::table.on(adjustments::id.eq(member_deltas::adjustment_id)))
        .inner_join(purchases::table.on(purchases::id.eq(adjustments::purchase_id)))
        .filter(member_deltas::household_id.eq(household_id))
        .filter(adjustments::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .select((
            purchases::occurred_at,
            member_deltas::member_id,
            member_deltas::amount_delta_yen,
        ))
        .load::<MemberFact>(&mut conn)
        .await
        .map_err(infrastructure)?;

    let mut totals = BTreeMap::<(String, Uuid), i64>::new();
    for (occurred_at, member_id, amount) in burdens
        .into_iter()
        .chain(recorded_burdens)
        .chain(correction_burdens)
        .chain(recorded_deltas)
    {
        add_amount(&mut totals, (period_string(occurred_at), member_id), amount)?;
    }
    let member_ids = totals.keys().map(|(_, id)| *id).collect::<BTreeSet<_>>();
    let names = if member_ids.is_empty() {
        BTreeMap::new()
    } else {
        public::household_members::table
            .inner_join(
                public::members::table
                    .on(public::members::id.eq(public::household_members::member_id)),
            )
            .filter(public::household_members::household_id.eq(household_id))
            .filter(public::household_members::member_id.eq_any(member_ids))
            .select((
                public::household_members::member_id,
                public::members::display_name,
            ))
            .load::<(Uuid, String)>(&mut conn)
            .await
            .map_err(infrastructure)?
            .into_iter()
            .collect::<BTreeMap<_, _>>()
    };
    let items = totals
        .into_iter()
        .filter_map(|((period, member_id), amount_yen)| {
            names
                .get(&member_id)
                .map(|member_name| MonthlyMemberSpendingProjection {
                    period,
                    member_id,
                    member_name: member_name.clone(),
                    amount_yen,
                })
        })
        .collect();
    let has_unattributed_purchases =
        unattributed_purchases(&mut conn, household_id, start, end).await?;
    Ok(MonthlyMemberSpendingReportProjection {
        items,
        has_unattributed_purchases,
    })
}

async fn unattributed_purchases(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<bool, MonthlySpendingQueryError> {
    use public::{
        correction_member_burdens, purchase_allocations, purchase_corrections,
        purchase_member_burdens, purchases,
    };
    let allocations = purchase_allocations::table
        .inner_join(purchases::table.on(purchases::id.eq(purchase_allocations::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .select((
            purchase_allocations::purchase_id,
            purchase_allocations::item_id,
            purchase_allocations::pool_id,
            purchase_allocations::amount_yen,
        ))
        .load::<(Uuid, Uuid, Uuid, i64)>(conn)
        .await
        .map_err(infrastructure)?;
    let burdens = purchase_member_burdens::table
        .inner_join(purchases::table.on(purchases::id.eq(purchase_member_burdens::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .filter(purchase_member_burdens::household_id.eq(household_id))
        .select((
            purchase_member_burdens::purchase_id,
            purchase_member_burdens::item_id,
            purchase_member_burdens::pool_id,
            purchase_member_burdens::amount_yen,
        ))
        .load::<(Uuid, Uuid, Uuid, i64)>(conn)
        .await
        .map_err(infrastructure)?;
    let mut allocation_totals = BTreeMap::<(Uuid, Uuid, Uuid), i64>::new();
    let mut burden_totals = BTreeMap::<(Uuid, Uuid, Uuid), i64>::new();
    for (purchase, item, pool, amount) in allocations {
        add_amount(&mut allocation_totals, (purchase, item, pool), amount)?;
    }
    for (purchase, item, pool, amount) in burdens {
        add_amount(&mut burden_totals, (purchase, item, pool), amount)?;
    }
    if allocation_totals.iter().any(|(key, amount)| {
        *amount != 0 && burden_totals.get(key).copied().unwrap_or(0) != *amount
    }) {
        return Ok(true);
    }

    let corrections = purchase_corrections::table
        .inner_join(purchases::table.on(purchases::id.eq(purchase_corrections::purchase_id)))
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::occurred_at.ge(start))
        .filter(purchases::occurred_at.lt(end))
        .filter(purchases::status.eq("POSTED"))
        .filter(purchases::review_status.eq(ReviewStatus::Confirmed.as_str()))
        .select((
            purchase_corrections::id,
            purchase_corrections::amount_delta_yen,
        ))
        .load::<(Uuid, i64)>(conn)
        .await
        .map_err(infrastructure)?;
    let correction_ids = corrections.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    if correction_ids.is_empty() {
        return Ok(false);
    }
    let correction_burden_rows = correction_member_burdens::table
        .filter(correction_member_burdens::household_id.eq(household_id))
        .filter(correction_member_burdens::correction_id.eq_any(correction_ids))
        .select((
            correction_member_burdens::correction_id,
            correction_member_burdens::amount_delta_yen,
        ))
        .load::<(Uuid, i64)>(conn)
        .await
        .map_err(infrastructure)?;
    let mut correction_totals = BTreeMap::<Uuid, i64>::new();
    for (id, amount) in correction_burden_rows {
        add_amount(&mut correction_totals, id, amount)?;
    }
    Ok(corrections
        .into_iter()
        .any(|(id, amount)| correction_totals.get(&id).copied().unwrap_or(0) != amount))
}

async fn require_member(
    conn: &mut diesel_async::AsyncPgConnection,
    actor_id: Uuid,
    household_id: Uuid,
) -> Result<(), MonthlySpendingQueryError> {
    if household_postgres::household_access::active_member_role(conn, household_id, actor_id)
        .await
        .map_err(infrastructure)?
        .is_some()
    {
        Ok(())
    } else {
        Err(MonthlySpendingQueryError::HouseholdNotFound)
    }
}

fn period_range(
    from: &str,
    to: &str,
) -> Result<(DateTime<Utc>, DateTime<Utc>), MonthlySpendingQueryError> {
    let start_date = NaiveDate::parse_from_str(&format!("{from}-01"), "%Y-%m-%d")
        .map_err(|_| MonthlySpendingQueryError::InvalidPeriod)?;
    let to_date = NaiveDate::parse_from_str(&format!("{to}-01"), "%Y-%m-%d")
        .map_err(|_| MonthlySpendingQueryError::InvalidPeriod)?;
    let upper_bound = start_date
        .checked_add_months(chrono::Months::new(120))
        .ok_or(MonthlySpendingQueryError::InvalidPeriod)?;
    if to_date < start_date || to_date > upper_bound {
        return Err(MonthlySpendingQueryError::InvalidPeriod);
    }
    let next_month = to_date
        .checked_add_months(chrono::Months::new(1))
        .ok_or(MonthlySpendingQueryError::InvalidPeriod)?;
    let tokyo = horse_postgres_common::TOKYO_OFFSET;
    let start = tokyo
        .from_local_datetime(
            &start_date
                .and_hms_opt(0, 0, 0)
                .ok_or(MonthlySpendingQueryError::InvalidPeriod)?,
        )
        .single()
        .ok_or(MonthlySpendingQueryError::InvalidPeriod)?;
    let end = tokyo
        .from_local_datetime(
            &next_month
                .and_hms_opt(0, 0, 0)
                .ok_or(MonthlySpendingQueryError::InvalidPeriod)?,
        )
        .single()
        .ok_or(MonthlySpendingQueryError::InvalidPeriod)?;
    Ok((start.with_timezone(&Utc), end.with_timezone(&Utc)))
}

fn period_string(value: DateTime<Utc>) -> String {
    let tokyo = horse_postgres_common::TOKYO_OFFSET;
    let local = value.with_timezone(&tokyo);
    format!("{:04}-{:02}", local.year(), local.month())
}

fn add_amount<K: Ord>(
    totals: &mut BTreeMap<K, i64>,
    key: K,
    amount: i64,
) -> Result<(), MonthlySpendingQueryError> {
    let total = totals.entry(key).or_default();
    *total = total
        .checked_add(amount)
        .ok_or(MonthlySpendingQueryError::AmountOutOfRange)?;
    Ok(())
}

fn infrastructure(error: diesel::result::Error) -> MonthlySpendingQueryError {
    MonthlySpendingQueryError::Infrastructure(format!("{error:?}"))
}
