use chrono::NaiveDate;
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::RunQueryDsl;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(crate) async fn ensure_and_lock_periods(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    period_starts: &BTreeSet<NaiveDate>,
) -> Result<BTreeMap<NaiveDate, (String, i64)>, diesel::result::Error> {
    use horse_postgres_common::schema::public::accounting_periods;

    for &period_start in period_starts {
        diesel::insert_into(accounting_periods::table)
            .values((
                accounting_periods::household_id.eq(household_id),
                accounting_periods::period_start.eq(period_start),
                accounting_periods::status.eq("OPEN"),
                accounting_periods::revision.eq(1_i64),
            ))
            .on_conflict((
                accounting_periods::household_id,
                accounting_periods::period_start,
            ))
            .do_nothing()
            .execute(&mut *conn)
            .await?;
    }
    let period_dates = period_starts.iter().copied().collect::<Vec<_>>();
    let locked_periods = accounting_periods::table
        .filter(accounting_periods::household_id.eq(household_id))
        .filter(accounting_periods::period_start.eq_any(&period_dates))
        .order(accounting_periods::period_start.asc())
        .for_update()
        .select((
            accounting_periods::period_start,
            accounting_periods::status,
            accounting_periods::revision,
        ))
        .load::<(NaiveDate, String, i64)>(&mut *conn)
        .await?;

    Ok(locked_periods
        .into_iter()
        .map(|(period_start, status, revision)| (period_start, (status, revision)))
        .collect())
}
