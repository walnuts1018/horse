use chrono::{DateTime, Datelike, Utc};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{BigInt, Bool, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use horse_household_change::UiChangeDescriptor;
use horse_postgres_common::{PgPool, TOKYO_OFFSET, insert_ui_change};
use household_postgres::household_access::{
    active_member_role, active_member_role_in_snapshot, lock_household_for_update,
};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug)]
pub enum Error {
    InvalidInput,
    NotFound,
    Conflict,
    ClosedPeriod,
    Database(diesel::result::Error),
    Pool(String),
}

impl From<diesel::result::Error> for Error {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, QueryableByName, Serialize)]
pub struct SharedDeposit {
    #[diesel(sql_type = SqlUuid)]
    pub id: Uuid,
    #[diesel(sql_type = BigInt)]
    pub revision: i64,
    #[diesel(sql_type = Text)]
    pub state: String,
    #[diesel(sql_type = SqlUuid)]
    pub member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    pub amount_yen: i64,
    #[diesel(sql_type = Timestamptz)]
    pub occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Nullable<Text>)]
    pub description: Option<String>,
}

pub struct Search {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub member_id: Option<Uuid>,
    pub amount_yen: Option<i64>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub include_cancelled: bool,
    pub before: Option<(DateTime<Utc>, Uuid)>,
    pub limit: i64,
}

pub async fn search(pool: &PgPool, query: Search) -> Result<Vec<SharedDeposit>, Error> {
    if !(1..=101).contains(&query.limit)
        || query
            .from
            .zip(query.to)
            .is_some_and(|(from, to)| from >= to)
        || query
            .amount_yen
            .is_some_and(|amount| !(1..=bookkeeping_domain::MAX_YEN).contains(&amount))
    {
        return Err(Error::InvalidInput);
    }
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| Error::Pool(error.to_string()))?;
    pooled
        .build_transaction()
        .repeatable_read()
        .read_only()
        .run(async move |conn| {
            let role =
                active_member_role_in_snapshot(conn, query.household_id, query.actor_id).await?;
            authorize(role.as_deref(), Operation::FinancialData).map_err(|_| Error::NotFound)?;
            let (before_at, before_id) = query.before.unzip();
            Ok(sql_query(
                "SELECT id, revision, state, member_id, amount_yen, occurred_at, description
                 FROM current_shared_deposits
                 WHERE household_id = $1 AND ($2 OR state = 'active')
                   AND ($3 IS NULL OR member_id = $3)
                   AND ($4 IS NULL OR amount_yen = $4)
                   AND ($5 IS NULL OR occurred_at >= $5)
                   AND ($6 IS NULL OR occurred_at < $6)
                   AND ($7 IS NULL OR (occurred_at, id) < ($7, $8))
                 ORDER BY occurred_at DESC, id DESC LIMIT $9",
            )
            .bind::<SqlUuid, _>(query.household_id)
            .bind::<Bool, _>(query.include_cancelled)
            .bind::<Nullable<SqlUuid>, _>(query.member_id)
            .bind::<Nullable<BigInt>, _>(query.amount_yen)
            .bind::<Nullable<Timestamptz>, _>(query.from)
            .bind::<Nullable<Timestamptz>, _>(query.to)
            .bind::<Nullable<Timestamptz>, _>(before_at)
            .bind::<Nullable<SqlUuid>, _>(before_id)
            .bind::<BigInt, _>(query.limit)
            .load(conn)
            .await?)
        })
        .await
}

#[derive(Clone)]
pub struct Replacement {
    pub member_id: Uuid,
    pub amount_yen: i64,
    pub occurred_at: DateTime<Utc>,
    pub description: Option<String>,
}

pub enum Change {
    Update(Replacement),
    Cancel,
}

impl Change {
    fn state(&self) -> &'static str {
        match self {
            Self::Update(_) => "active",
            Self::Cancel => "cancelled",
        }
    }
}

pub struct Revise {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub deposit_id: Uuid,
    pub expected_revision: i64,
    pub idempotency_key: String,
    pub reason: String,
    pub change: Change,
}

pub struct RevisionResult {
    pub deposit: SharedDeposit,
    pub replayed: bool,
}

pub async fn revise(pool: &PgPool, mut command: Revise) -> Result<RevisionResult, Error> {
    if command.expected_revision < 1
        || command.idempotency_key.trim().is_empty()
        || !valid_text(&command.idempotency_key)
    {
        return Err(Error::InvalidInput);
    }
    command.reason = command.reason.trim().to_owned();
    if command.reason.is_empty() || !valid_text(&command.reason) {
        return Err(Error::InvalidInput);
    }
    if let Change::Update(update) = &mut command.change {
        update.description = update
            .description
            .as_deref()
            .map(str::trim)
            .filter(|description| !description.is_empty())
            .map(str::to_owned);
        if !(1..=bookkeeping_domain::MAX_YEN).contains(&update.amount_yen)
            || update
                .description
                .as_deref()
                .is_some_and(|description| !valid_text(description))
            || update.occurred_at.with_timezone(&TOKYO_OFFSET).date_naive()
                > Utc::now().with_timezone(&TOKYO_OFFSET).date_naive()
        {
            return Err(Error::InvalidInput);
        }
    }
    let mut pooled = pool
        .get()
        .await
        .map_err(|error| Error::Pool(error.to_string()))?;
    pooled
        .transaction(async move |conn| revise_in_transaction(conn, command).await)
        .await
}

fn valid_text(value: &str) -> bool {
    value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

#[derive(QueryableByName)]
struct Revision {
    #[diesel(embed)]
    deposit: SharedDeposit,
    #[diesel(sql_type = SqlUuid)]
    recorded_by_member_id: Uuid,
    #[diesel(sql_type = Text)]
    reason: String,
}

async fn revise_in_transaction(
    conn: &mut AsyncPgConnection,
    command: Revise,
) -> Result<RevisionResult, Error> {
    if !lock_household_for_update(conn, command.household_id).await? {
        return Err(Error::NotFound);
    }
    let role = active_member_role(conn, command.household_id, command.actor_id).await?;
    authorize(role.as_deref(), Operation::FinancialData).map_err(|_| Error::NotFound)?;
    let revision = command
        .expected_revision
        .checked_add(1)
        .ok_or(Error::InvalidInput)?;
    let state = command.change.state();

    let prior = sql_query(
        "SELECT deposit_id AS id, revision, state, member_id, amount_yen, occurred_at, description,
                recorded_by_member_id, reason
         FROM shared_deposit_revisions WHERE household_id = $1 AND idempotency_key = $2",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<Text, _>(&command.idempotency_key)
    .get_result::<Revision>(conn)
    .await
    .optional()?;
    if let Some(prior) = prior {
        let deposit = prior.deposit;
        if deposit.id != command.deposit_id
            || deposit.revision != revision
            || deposit.state != state
            || prior.recorded_by_member_id != command.actor_id
            || prior.reason != command.reason
            || matches!(&command.change, Change::Update(update) if !same_details(&deposit, update))
        {
            return Err(Error::Conflict);
        }
        return Ok(RevisionResult {
            deposit,
            replayed: true,
        });
    }

    let current = sql_query(
        "SELECT id, revision, state, member_id, amount_yen, occurred_at, description
         FROM current_shared_deposits WHERE household_id = $1 AND id = $2",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<SqlUuid, _>(command.deposit_id)
    .get_result::<SharedDeposit>(conn)
    .await
    .optional()?
    .ok_or(Error::NotFound)?;
    if current.revision != command.expected_revision || current.state != "active" {
        return Err(Error::Conflict);
    }
    ensure_open_date(conn, command.household_id, current.occurred_at).await?;

    let (details, event_type, changed_fields) = match command.change {
        Change::Update(update) => {
            if active_member_role(conn, command.household_id, update.member_id)
                .await?
                .is_none()
            {
                return Err(Error::NotFound);
            }
            ensure_open_date(conn, command.household_id, update.occurred_at).await?;
            (
                update,
                "funding.updated",
                &["memberId", "amountYen", "occurredAt", "description"][..],
            )
        }
        Change::Cancel => (
            Replacement {
                member_id: current.member_id,
                amount_yen: current.amount_yen,
                occurred_at: current.occurred_at,
                description: current.description,
            },
            "funding.cancelled",
            &["state"][..],
        ),
    };

    let deposit = sql_query(
        "INSERT INTO shared_deposit_revisions (
            household_id, deposit_id, revision, state, member_id, amount_yen, occurred_at,
            description, reason, recorded_by_member_id, idempotency_key
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
        RETURNING deposit_id AS id, revision, state, member_id, amount_yen, occurred_at, description",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<SqlUuid, _>(command.deposit_id)
    .bind::<BigInt, _>(revision)
    .bind::<Text, _>(state)
    .bind::<SqlUuid, _>(details.member_id)
    .bind::<BigInt, _>(details.amount_yen)
    .bind::<Timestamptz, _>(details.occurred_at)
    .bind::<Nullable<Text>, _>(details.description)
    .bind::<Text, _>(command.reason)
    .bind::<SqlUuid, _>(command.actor_id)
    .bind::<Text, _>(command.idempotency_key)
    .get_result(conn)
    .await?;
    insert_ui_change(
        conn,
        command.household_id,
        command.deposit_id,
        revision,
        command.actor_id,
        Utc::now(),
        UiChangeDescriptor::new(event_type, "ledger", changed_fields.iter().copied()),
    )
    .await?;
    Ok(RevisionResult {
        deposit,
        replayed: false,
    })
}

fn same_details(deposit: &SharedDeposit, replacement: &Replacement) -> bool {
    deposit.member_id == replacement.member_id
        && deposit.amount_yen == replacement.amount_yen
        && deposit.occurred_at.timestamp_micros() == replacement.occurred_at.timestamp_micros()
        && deposit.description == replacement.description
}

async fn ensure_open_date(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    occurred_at: DateTime<Utc>,
) -> Result<(), Error> {
    let period = occurred_at
        .with_timezone(&TOKYO_OFFSET)
        .date_naive()
        .with_day(1)
        .ok_or(Error::InvalidInput)?;
    if bookkeeping_postgres::period_lock::is_period_frozen(conn, household_id, period).await? {
        return Err(Error::ClosedPeriod);
    }
    Ok(())
}
