use chrono::{Datelike, NaiveDate};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{BigInt, Bool, Date, Text, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{AsyncPgConnection, PgPool};
use household_postgres::household_access;
use uuid::Uuid;

#[derive(Debug)]
pub enum Error {
    Unavailable,
    Denied,
    Invalid,
    Conflict,
    Stale,
    Database(diesel::result::Error),
}

impl From<diesel::result::Error> for Error {
    fn from(value: diesel::result::Error) -> Self {
        Self::Database(value)
    }
}

#[derive(Debug, PartialEq, Eq, QueryableByName)]
pub struct Alias {
    #[diesel(sql_type = Text)]
    pub alias_name: String,
    #[diesel(sql_type = Text)]
    pub display_name: String,
}

#[derive(Debug, PartialEq, Eq, QueryableByName)]
pub struct MerchantSpending {
    #[diesel(sql_type = Text)]
    pub name: String,
    #[diesel(sql_type = BigInt)]
    pub amount_yen: i64,
}

fn normalize_name(raw: &str) -> Result<&str, Error> {
    let trimmed = raw.trim_matches([' ', '　']);
    if trimmed.is_empty() || trimmed.chars().count() > 200 || trimmed.chars().any(char::is_control)
    {
        return Err(Error::Invalid);
    }
    Ok(trimmed)
}

async fn require_authorized(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    actor: Uuid,
    operation: Operation,
) -> Result<(), Error> {
    let role = household_access::active_member_role(conn, household, actor).await?;
    authorize(role.as_deref(), operation).map_err(|_| Error::Denied)?;
    Ok(())
}

pub async fn list(pool: &PgPool, household: Uuid, actor: Uuid) -> Result<Vec<Alias>, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        require_authorized(conn, household, actor, Operation::ManageHousehold).await?;
        read(conn, household).await
    })
    .await
}

async fn read(conn: &mut AsyncPgConnection, household: Uuid) -> Result<Vec<Alias>, Error> {
    Ok(sql_query(
        "SELECT alias_name, display_name FROM merchant_aliases
         WHERE household_id = $1 ORDER BY display_name, alias_name",
    )
    .bind::<SqlUuid, _>(household)
    .load::<Alias>(conn)
    .await?)
}

pub async fn save(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
    alias_name: &str,
    display_name: &str,
    expected_display_name: Option<&str>,
) -> Result<Vec<Alias>, Error> {
    let alias_name = normalize_name(alias_name)?;
    let display_name = normalize_name(display_name)?;
    let expected_display_name = expected_display_name.map(normalize_name).transpose()?;
    if alias_name == display_name {
        return Err(Error::Invalid);
    }

    change(
        pool,
        household,
        actor,
        alias_name,
        expected_display_name,
        Some(display_name),
    )
    .await
}

pub async fn remove(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
    alias_name: &str,
    expected_display_name: &str,
) -> Result<Vec<Alias>, Error> {
    change(
        pool,
        household,
        actor,
        normalize_name(alias_name)?,
        Some(normalize_name(expected_display_name)?),
        None,
    )
    .await
}

async fn change(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
    alias_name: &str,
    expected: Option<&str>,
    display: Option<&str>,
) -> Result<Vec<Alias>, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        // 登録の前後で別表記を照合するため、同じ家計簿の設定を直列に更新する。
        if !household_access::lock_household_for_update(conn, household).await? {
            return Err(Error::Denied);
        }
        require_authorized(conn, household, actor, Operation::ManageHousehold).await?;
        let current = sql_query(
            "SELECT alias_name, display_name FROM merchant_aliases
             WHERE household_id = $1 AND alias_name = $2",
        )
        .bind::<SqlUuid, _>(household)
        .bind::<Text, _>(alias_name)
        .get_result::<Alias>(conn)
        .await
        .optional()?;
        if current.as_ref().map(|row| row.display_name.as_str()) != expected {
            return Err(Error::Stale);
        }
        if let Some(display_name) = display {
            let rows = read(conn, household).await?;
            if rows
                .iter()
                .any(|entry| entry.alias_name == display_name || entry.display_name == alias_name)
            {
                return Err(Error::Conflict);
            }
            if current.is_none() && rows.len() >= 500 {
                return Err(Error::Invalid);
            }
            sql_query(
                "INSERT INTO merchant_aliases (household_id, alias_name, display_name)
                 VALUES ($1, $2, $3)
                 ON CONFLICT (household_id, alias_name) DO UPDATE
                 SET display_name = EXCLUDED.display_name",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<Text, _>(alias_name)
            .bind::<Text, _>(display_name)
            .execute(conn)
            .await?;
        } else {
            sql_query("DELETE FROM merchant_aliases WHERE household_id = $1 AND alias_name = $2")
                .bind::<SqlUuid, _>(household)
                .bind::<Text, _>(alias_name)
                .execute(conn)
                .await?;
        }
        read(conn, household).await
    })
    .await
}

pub async fn spending(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
    month: &str,
    include_pending: bool,
) -> Result<Vec<MerchantSpending>, Error> {
    if month.len() != 7 {
        return Err(Error::Invalid);
    }
    let start = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
        .ok()
        .filter(|date| date.year() >= 1)
        .ok_or(Error::Invalid)?;
    let end = start
        .checked_add_months(chrono::Months::new(1))
        .ok_or(Error::Invalid)?;
    let mut conn = pool.get().await.map_err(|_| Error::Unavailable)?;
    conn.transaction::<_, Error, _>(async |conn| {
        require_authorized(conn, household, actor, Operation::FinancialData).await?;
        Ok(sql_query(
            "SELECT merchant_reporting_name(p.household_id, p.merchant) AS name,
                sum(f.amount_yen)::bigint AS amount_yen
         FROM category_spending_facts f
         JOIN purchases p ON p.household_id = f.household_id AND p.id = f.purchase_id
         WHERE f.household_id = $1
           AND f.occurred_at >= ($2::date::timestamp AT TIME ZONE 'Asia/Tokyo')
           AND f.occurred_at < ($3::date::timestamp AT TIME ZONE 'Asia/Tokyo')
           AND ($4 OR NOT f.pending)
         GROUP BY 1 ORDER BY 2 DESC, 1",
        )
        .bind::<SqlUuid, _>(household)
        .bind::<Date, _>(start)
        .bind::<Date, _>(end)
        .bind::<Bool, _>(include_pending)
        .load::<MerchantSpending>(conn)
        .await?)
    })
    .await
}
