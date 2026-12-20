use bookkeeping_application::{actual_settlement::ActualSettlement, ui_changes::purchase_updated};
use chrono::{DateTime, Datelike, Utc};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{BigInt, Bool, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TOKYO_OFFSET, TransactionError, insert_ui_change,
    with_serializable_transaction,
};
use serde::Serialize;
use uuid::Uuid;

pub const MAX_CORRECTIONS: usize = 100;

#[derive(Clone, Copy)]
pub struct Actor {
    pub household_id: Uuid,
    pub member_id: Uuid,
}

pub struct TimestampCorrection {
    pub purchase_id: Uuid,
    pub expected_revision: i64,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug)]
pub enum Error {
    InvalidInput,
    Forbidden,
    Conflict,
    UnsafeChange,
    AdjustedPurchase,
    Persistence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CorrectedTimestamp {
    pub purchase_id: Uuid,
    pub revision: i64,
    pub before_occurred_at: DateTime<Utc>,
    pub before_date_precision: String,
    pub occurred_at: DateTime<Utc>,
    pub changed: bool,
}

type TxError = TransactionError<Error>;

fn reject(error: Error) -> TxError {
    TransactionError::Workflow(error)
}

#[derive(QueryableByName)]
struct Purchase {
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    date_precision: String,
    #[diesel(sql_type = Bool)]
    recorded: bool,
    #[diesel(sql_type = Bool)]
    supports_timestamp_change: bool,
    #[diesel(sql_type = Bool)]
    has_adjustments: bool,
}

#[derive(QueryableByName)]
struct Prior {
    #[diesel(sql_type = SqlUuid)]
    member_id: Uuid,
    #[diesel(sql_type = Timestamptz)]
    before_occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    before_date_precision: String,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
}

pub async fn correct(
    pool: &PgPool,
    actor: Actor,
    mut requests: Vec<TimestampCorrection>,
) -> Result<Vec<CorrectedTimestamp>, Error> {
    if requests.is_empty() || requests.len() > MAX_CORRECTIONS {
        return Err(Error::InvalidInput);
    }
    requests.sort_unstable_by_key(|request| request.purchase_id);
    if requests
        .iter()
        .any(|request| request.purchase_id.is_nil() || request.expected_revision < 1)
        || requests
            .windows(2)
            .any(|pair| pair[0].purchase_id == pair[1].purchase_id)
    {
        return Err(Error::InvalidInput);
    }
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            if !household_postgres::household_access::lock_household_for_share(
                conn,
                actor.household_id,
            )
            .await?
            {
                return Err(reject(Error::Forbidden));
            }
            let (role, _) = household_postgres::household_access::active_membership_for_share(
                conn,
                actor.household_id,
                actor.member_id,
            )
            .await?
            .ok_or_else(|| reject(Error::Forbidden))?;
            authorize(Some(&role), Operation::FinancialData)
                .map_err(|_| reject(Error::Forbidden))?;
            let now = Utc::now();
            let before = settlement(conn, actor.household_id, now).await?;
            let mut changes = Vec::with_capacity(requests.len());
            for request in requests {
                changes.push(correct_one(conn, actor, now, request).await?);
            }
            if before != settlement(conn, actor.household_id, now).await? {
                return Err(reject(Error::UnsafeChange));
            }
            Ok(changes)
        })
    })
    .await
    .map_err(|error| match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error)
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error)
                || horse_postgres_common::is_unique_violation(&error) =>
        {
            Error::Conflict
        }
        _ => Error::Persistence,
    })
}

async fn settlement(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    as_of: DateTime<Utc>,
) -> Result<ActualSettlement, TxError> {
    super::settlement_query::live_outstanding(conn, household, as_of)
        .await
        .map_err(|_| reject(Error::Persistence))
}

async fn correct_one(
    conn: &mut AsyncPgConnection,
    actor: Actor,
    now: DateTime<Utc>,
    request: TimestampCorrection,
) -> Result<CorrectedTimestamp, TxError> {
    // データベースの精度に合わせて比較し、マイクロ秒未満の精度の再送を同じ要求として扱う。
    let occurred_at = DateTime::from_timestamp_micros(request.occurred_at.timestamp_micros())
        .ok_or_else(|| reject(Error::InvalidInput))?;
    let row = sql_query(
        "
        SELECT p.revision, p.occurred_at, p.date_precision,
               (p.status = 'POSTED' AND p.review_status = 'confirmed') AS recorded,
               (EXISTS (SELECT 1 FROM purchase_payers pay
                        WHERE pay.household_id = p.household_id AND pay.purchase_id = p.id)
                AND NOT EXISTS (SELECT 1 FROM journals j
                                 WHERE j.household_id = p.household_id AND j.source_id = p.id)
                AND NOT EXISTS (SELECT 1 FROM purchase_corrections c
                                 WHERE c.household_id = p.household_id AND c.purchase_id = p.id)
               ) AS supports_timestamp_change,
               EXISTS (SELECT 1 FROM recorded_purchase_adjustments a
                       WHERE a.household_id = p.household_id AND a.purchase_id = p.id) AS has_adjustments
        FROM purchases p WHERE p.household_id = $1 AND p.id = $2 FOR UPDATE OF p
    ",
    )
    .bind::<SqlUuid, _>(actor.household_id)
    .bind::<SqlUuid, _>(request.purchase_id)
    .get_result::<Purchase>(conn)
    .await
    .optional()?
    .ok_or_else(|| reject(Error::Forbidden))?;

    let next_revision = request
        .expected_revision
        .checked_add(1)
        .ok_or_else(|| reject(Error::InvalidInput))?;
    if let Some(prior) = sql_query(
        "
        SELECT member_id, before_occurred_at, before_date_precision, occurred_at
        FROM purchase_timestamp_corrections
        WHERE household_id = $1 AND purchase_id = $2 AND base_revision = $3
    ",
    )
    .bind::<SqlUuid, _>(actor.household_id)
    .bind::<SqlUuid, _>(request.purchase_id)
    .bind::<BigInt, _>(request.expected_revision)
    .get_result::<Prior>(conn)
    .await
    .optional()?
    {
        if prior.member_id != actor.member_id || prior.occurred_at != occurred_at {
            return Err(reject(Error::Conflict));
        }
        return Ok(CorrectedTimestamp {
            purchase_id: request.purchase_id,
            revision: next_revision,
            before_occurred_at: prior.before_occurred_at,
            before_date_precision: prior.before_date_precision,
            occurred_at,
            changed: true,
        });
    }
    if row.revision != request.expected_revision || !row.recorded {
        return Err(reject(Error::Conflict));
    }
    if row.has_adjustments {
        return Err(reject(Error::AdjustedPurchase));
    }
    let local = row.occurred_at.with_timezone(&TOKYO_OFFSET).date_naive();
    if !row.supports_timestamp_change
        || !matches!(row.date_precision.as_str(), "DATE_ONLY" | "DATE_TIME")
        || occurred_at > now
        || row.occurred_at > now
        || local != occurred_at.with_timezone(&TOKYO_OFFSET).date_naive()
        || bookkeeping_postgres::period_lock::is_period_frozen(
            conn,
            actor.household_id,
            local
                .with_day(1)
                .ok_or_else(|| reject(Error::InvalidInput))?,
        )
        .await?
    {
        return Err(reject(Error::UnsafeChange));
    }
    let output = CorrectedTimestamp {
        purchase_id: request.purchase_id,
        revision: next_revision,
        before_occurred_at: row.occurred_at,
        before_date_precision: row.date_precision,
        occurred_at,
        changed: true,
    };
    if row.occurred_at == occurred_at && output.before_date_precision == "DATE_TIME" {
        return Ok(CorrectedTimestamp {
            revision: row.revision,
            changed: false,
            ..output
        });
    }
    sql_query(
        "
        INSERT INTO purchase_timestamp_corrections (
            household_id, purchase_id, base_revision, member_id, before_occurred_at,
            before_date_precision, occurred_at, changed_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
    ",
    )
    .bind::<SqlUuid, _>(actor.household_id)
    .bind::<SqlUuid, _>(request.purchase_id)
    .bind::<BigInt, _>(request.expected_revision)
    .bind::<SqlUuid, _>(actor.member_id)
    .bind::<Timestamptz, _>(row.occurred_at)
    .bind::<Text, _>(&output.before_date_precision)
    .bind::<Timestamptz, _>(occurred_at)
    .bind::<Timestamptz, _>(now)
    .execute(conn)
    .await?;

    // 日付と精算の寄与を維持するため、購入の時刻・精度・版以外の値を書き換えない。
    sql_query(
        "
        UPDATE purchases
        SET occurred_at = $3, date_precision = 'DATE_TIME', revision = $4, updated_at = $5
        WHERE household_id = $1 AND id = $2
    ",
    )
    .bind::<SqlUuid, _>(actor.household_id)
    .bind::<SqlUuid, _>(request.purchase_id)
    .bind::<Timestamptz, _>(occurred_at)
    .bind::<BigInt, _>(next_revision)
    .bind::<Timestamptz, _>(now)
    .execute(conn)
    .await?;

    insert_ui_change(
        conn,
        actor.household_id,
        request.purchase_id,
        next_revision,
        actor.member_id,
        now,
        purchase_updated(["occurredAt", "datePrecision"]),
    )
    .await?;
    Ok(output)
}
