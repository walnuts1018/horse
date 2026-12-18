use chrono::NaiveDate;
use diesel::{
    ExpressionMethods, QueryDsl,
    dsl::{exists, select},
};
use diesel_async::RunQueryDsl;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// 月締めは過去の未締め月も繰越残高に含めるため、最後に締めた月以前は記帳できない。
pub async fn is_period_frozen(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
    period_start: NaiveDate,
) -> Result<bool, diesel::result::Error> {
    use horse_postgres_common::schema::public::accounting_periods;

    select(exists(
        accounting_periods::table
            .filter(accounting_periods::household_id.eq(household_id))
            .filter(accounting_periods::status.eq("CLOSED"))
            .filter(accounting_periods::period_start.ge(period_start)),
    ))
    .get_result(conn)
    .await
}

pub async fn lock_period_writes(
    conn: &mut diesel_async::AsyncPgConnection,
    household_id: Uuid,
) -> Result<(), diesel::result::Error> {
    // 月締めは対象月より前の未締め月の残高も繰り越すため、月をまたぐ記帳と月締めを家計単位で排他する。
    household_postgres::household_access::lock_household_for_share(conn, household_id).await?;
    Ok(())
}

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
