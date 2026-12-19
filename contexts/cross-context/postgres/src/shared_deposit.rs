use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_domain::funding_record::RecordFundingError;
use chrono::{DateTime, Datelike, FixedOffset, Utc};
use cross_context_application::funding_mutation::RecordSharedDeposit;
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{BigInt, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use horse_postgres_common::PgPool;
use household_postgres::household_access::{active_member_role, lock_household_for_update};
use uuid::Uuid;

type Failure = WorkflowFailure<RecordFundingError, String>;

#[derive(Debug, QueryableByName)]
struct Deposit {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    created_by_member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Nullable<Text>)]
    description: Option<String>,
}

pub async fn record(pool: &PgPool, mut command: RecordSharedDeposit) -> Result<Uuid, Failure> {
    if !(1..=1_000_000_000_000).contains(&command.amount_yen) {
        return Err(Failure::Decision(RecordFundingError::InvalidAmount));
    }
    if command.idempotency_key.trim().is_empty() || command.idempotency_key.len() > 200 {
        return Err(Failure::Decision(RecordFundingError::InvalidIdentifier));
    }
    command.description = command
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if command
        .description
        .as_deref()
        .is_some_and(|value| value.chars().count() > 200 || value.chars().any(char::is_control))
    {
        return Err(Failure::Decision(RecordFundingError::InvalidIdentifier));
    }
    let mut pooled = pool.get().await.map_err(infrastructure)?;
    pooled
        .transaction(async |conn| {
            record_in_transaction(conn, command)
                .await
                .map_err(DepositError)
        })
        .await
        .map_err(|DepositError(error)| error)
}

async fn record_in_transaction(
    conn: &mut AsyncPgConnection,
    command: RecordSharedDeposit,
) -> Result<Uuid, Failure> {
    if !lock_household_for_update(conn, command.household_id)
        .await
        .map_err(infrastructure)?
    {
        return Err(Failure::NotFound);
    }
    let role = active_member_role(conn, command.household_id, command.actor_id)
        .await
        .map_err(infrastructure)?;
    authorize(role.as_deref(), Operation::FinancialData).map_err(|_| Failure::NotFound)?;
    if let Some(deposit) = find_existing(conn, &command)
        .await
        .map_err(infrastructure)?
    {
        return verify_retry(deposit, &command);
    }
    if bookkeeping_postgres::record_transfer::has_recorded_transfer_key(
        conn,
        command.household_id,
        &command.idempotency_key,
    )
    .await
    .map_err(infrastructure)?
    {
        return Err(Failure::Conflict);
    }
    if active_member_role(conn, command.household_id, command.member_id)
        .await
        .map_err(infrastructure)?
        .is_none()
    {
        return Err(Failure::NotFound);
    }
    let japan = FixedOffset::east_opt(9 * 3600)
        .ok_or_else(|| Failure::Infrastructure("invalid accounting offset".into()))?;
    let deposit_date = command.occurred_at.with_timezone(&japan).date_naive();
    if deposit_date > Utc::now().with_timezone(&japan).date_naive() {
        return Err(Failure::Decision(RecordFundingError::InvalidIdentifier));
    }
    let period = deposit_date
        .with_day(1)
        .ok_or(Failure::Decision(RecordFundingError::InvalidIdentifier))?;
    if bookkeeping_postgres::period_lock::is_period_frozen(conn, command.household_id, period)
        .await
        .map_err(infrastructure)?
    {
        return Err(Failure::Decision(
            RecordFundingError::AccountingPeriodClosed,
        ));
    }
    let id = Uuid::now_v7();
    sql_query("INSERT INTO shared_deposits
             (id, household_id, member_id, created_by_member_id, amount_yen, occurred_at, idempotency_key, description)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind::<SqlUuid, _>(id)
        .bind::<SqlUuid, _>(command.household_id)
        .bind::<SqlUuid, _>(command.member_id)
        .bind::<SqlUuid, _>(command.actor_id)
        .bind::<BigInt, _>(command.amount_yen)
        .bind::<Timestamptz, _>(command.occurred_at)
        .bind::<Text, _>(&command.idempotency_key)
        .bind::<Nullable<Text>, _>(command.description.as_deref())
        .execute(conn)
        .await.map_err(infrastructure)?;
    horse_postgres_common::insert_ui_change(
        conn,
        command.household_id,
        id,
        1,
        command.actor_id,
        Utc::now(),
        bookkeeping_application::ui_changes::funding_recorded(["amountYen"]),
    )
    .await
    .map_err(infrastructure)?;
    Ok(id)
}

impl From<diesel::result::Error> for DepositError {
    fn from(error: diesel::result::Error) -> Self {
        Self(infrastructure(error))
    }
}

struct DepositError(Failure);

async fn find_existing(
    conn: &mut AsyncPgConnection,
    command: &RecordSharedDeposit,
) -> Result<Option<Deposit>, diesel::result::Error> {
    sql_query(
        "SELECT id, member_id, created_by_member_id, amount_yen, occurred_at, description
               FROM shared_deposits WHERE household_id = $1 AND idempotency_key = $2",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<Text, _>(&command.idempotency_key)
    .get_result(conn)
    .await
    .optional()
}

fn verify_retry(existing: Deposit, command: &RecordSharedDeposit) -> Result<Uuid, Failure> {
    if existing.member_id != command.member_id
        || existing.created_by_member_id != command.actor_id
        || existing.amount_yen != command.amount_yen
        || existing.occurred_at.timestamp_micros() != command.occurred_at.timestamp_micros()
        || existing.description != command.description
    {
        return Err(Failure::Conflict);
    }
    Ok(existing.id)
}

fn infrastructure(error: impl std::fmt::Debug) -> Failure {
    Failure::Infrastructure(format!("{error:?}"))
}
