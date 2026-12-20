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
use uuid::Uuid;

#[derive(Debug)]
pub enum Error {
    InvalidInput,
    NotFound,
    Conflict,
    ClosedPeriod,
    Unsupported,
    Matched,
    InvalidJournal,
    Database(diesel::result::Error),
    Pool(String),
}

impl From<diesel::result::Error> for Error {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Gift,
    Settlement,
    Repayment,
}

impl Kind {
    fn stored(self) -> &'static str {
        match self {
            Self::Gift => "GIFT",
            Self::Settlement => "ADVANCE",
            Self::Repayment => "REPAYMENT",
        }
    }
}

#[derive(Debug, QueryableByName)]
pub struct PersonalTransfer {
    #[diesel(sql_type = SqlUuid)]
    pub id: Uuid,
    #[diesel(sql_type = Text)]
    pub original_kind: String,
    #[diesel(sql_type = Text)]
    pub kind: String,
    #[diesel(sql_type = BigInt)]
    pub revision: i64,
    #[diesel(sql_type = Text)]
    pub state: String,
    #[diesel(sql_type = SqlUuid)]
    pub from_member_id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    pub to_member_id: Uuid,
    #[diesel(sql_type = BigInt)]
    pub amount_yen: i64,
    #[diesel(sql_type = Timestamptz)]
    pub occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    pub description: String,
    #[diesel(sql_type = Bool)]
    pub editable: bool,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    pub loan_id: Option<Uuid>,
    #[diesel(sql_type = Bool)]
    pub matched: bool,
    #[diesel(sql_type = Bool)]
    pub account_backed: bool,
}

pub struct Search {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub original_kind: Kind,
    pub from_member_id: Option<Uuid>,
    pub to_member_id: Option<Uuid>,
    pub amount_yen: Option<i64>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub include_cancelled: bool,
    pub before: Option<(DateTime<Utc>, Uuid)>,
    pub limit: i64,
}

const FIELDS: &str = "id, original_kind, kind, revision, state, from_member_id, to_member_id, amount_yen, occurred_at, description, editable, loan_id, matched, account_backed";

pub async fn search(pool: &PgPool, query: Search) -> Result<Vec<PersonalTransfer>, Error> {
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
            Ok(sql_query(format!(
                "SELECT {FIELDS} FROM current_financial_transfers
             WHERE household_id = $1 AND original_kind = $2 AND ($3 OR state = 'active')
               AND ($4 IS NULL OR from_member_id = $4)
               AND ($5 IS NULL OR to_member_id = $5)
               AND ($6 IS NULL OR amount_yen = $6)
               AND ($7 IS NULL OR occurred_at >= $7)
               AND ($8 IS NULL OR occurred_at < $8)
               AND ($9 IS NULL OR (occurred_at, id) < ($9, $10))
             ORDER BY occurred_at DESC, id DESC LIMIT $11",
            ))
            .bind::<SqlUuid, _>(query.household_id)
            .bind::<Text, _>(query.original_kind.stored())
            .bind::<Bool, _>(query.include_cancelled)
            .bind::<Nullable<SqlUuid>, _>(query.from_member_id)
            .bind::<Nullable<SqlUuid>, _>(query.to_member_id)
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

pub struct Replacement {
    pub kind: Kind,
    pub from_member_id: Uuid,
    pub to_member_id: Uuid,
    pub amount_yen: i64,
    pub occurred_at: DateTime<Utc>,
    pub description: String,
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
    pub original_kind: Option<Kind>,
    pub transfer_id: Uuid,
    pub expected_revision: i64,
    pub idempotency_key: String,
    pub reason: String,
    pub change: Change,
}

pub struct RevisionResult {
    pub transfer: PersonalTransfer,
    pub replayed: bool,
}

pub async fn revise(pool: &PgPool, mut command: Revise) -> Result<RevisionResult, Error> {
    command.reason = command.reason.trim().to_owned();
    if command.expected_revision < 1
        || command.idempotency_key.trim().is_empty()
        || command.idempotency_key.len() > 200
        || !valid_text(&command.idempotency_key)
        || command.reason.is_empty()
        || !valid_text(&command.reason)
    {
        return Err(Error::InvalidInput);
    }
    if let Change::Update(update) = &mut command.change {
        update.description = update.description.trim().to_owned();
        if matches!(update.kind, Kind::Repayment)
            || !(1..=bookkeeping_domain::MAX_YEN).contains(&update.amount_yen)
            || !valid_text(&update.description)
            || update.from_member_id == update.to_member_id
            || update.occurred_at > Utc::now()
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
    transfer: PersonalTransfer,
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
    let original_kind = command.original_kind.map(Kind::stored);
    let prior = sql_query(
        "SELECT r.transfer_id AS id, t.kind AS original_kind, r.kind, r.revision, r.state,
                r.from_member_id, r.to_member_id, r.amount_yen, r.occurred_at, r.description,
                true AS editable, t.loan_id, false AS matched, false AS account_backed,
                r.recorded_by_member_id, r.reason
         FROM personal_transfer_revisions r JOIN transfers t ON t.household_id = r.household_id AND t.id = r.transfer_id
         WHERE r.household_id = $1 AND r.idempotency_key = $2",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<Text, _>(&command.idempotency_key)
    .get_result::<Revision>(conn)
    .await
    .optional()?;
    if let Some(prior) = prior {
        let original = prior.transfer;
        if original.id != command.transfer_id
            || original_kind.is_some_and(|kind| original.original_kind != kind)
            || original.revision != revision
            || original.state != state
            || prior.recorded_by_member_id != command.actor_id
            || prior.reason != command.reason
            || matches!(&command.change, Change::Update(update) if !same_details(&original, update))
        {
            return Err(Error::Conflict);
        }
        return Ok(RevisionResult {
            transfer: original,
            replayed: true,
        });
    }
    let current = load_current(conn, command.household_id, command.transfer_id).await?;
    if original_kind.is_some_and(|kind| current.original_kind != kind) {
        return Err(Error::NotFound);
    }
    if current.revision != command.expected_revision || current.state != "active" {
        return Err(Error::Conflict);
    }
    if current.original_kind == "REPAYMENT" && !matches!(command.change, Change::Cancel) {
        return Err(Error::Unsupported);
    }
    if current.matched {
        return Err(Error::Matched);
    }
    if !current.editable {
        return Err(Error::Unsupported);
    }
    ensure_open_date(conn, command.household_id, current.occurred_at).await?;
    if current.original_kind == "REPAYMENT" && current.account_backed {
        reverse_repayment_journal(conn, &command, current.occurred_at).await?;
    }
    let (kind, from_member_id, to_member_id, amount_yen, occurred_at, description, event_type) =
        match command.change {
            Change::Update(update) => {
                for member in [update.from_member_id, update.to_member_id] {
                    if active_member_role(conn, command.household_id, member)
                        .await?
                        .is_none()
                    {
                        return Err(Error::NotFound);
                    }
                }
                ensure_open_date(conn, command.household_id, update.occurred_at).await?;
                (
                    update.kind.stored(),
                    update.from_member_id,
                    update.to_member_id,
                    update.amount_yen,
                    update.occurred_at,
                    update.description,
                    "transfer.updated",
                )
            }
            Change::Cancel => (
                current.kind.as_str(),
                current.from_member_id,
                current.to_member_id,
                current.amount_yen,
                current.occurred_at,
                current.description,
                "transfer.cancelled",
            ),
        };

    sql_query(
        "INSERT INTO personal_transfer_revisions (
            household_id, transfer_id, revision, state, kind, from_member_id, to_member_id, amount_yen,
            occurred_at, description, reason, recorded_by_member_id, idempotency_key
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<SqlUuid, _>(command.transfer_id)
    .bind::<BigInt, _>(revision)
    .bind::<Text, _>(state)
    .bind::<Text, _>(kind)
    .bind::<SqlUuid, _>(from_member_id)
    .bind::<SqlUuid, _>(to_member_id)
    .bind::<BigInt, _>(amount_yen)
    .bind::<Timestamptz, _>(occurred_at)
    .bind::<Text, _>(description)
    .bind::<Text, _>(command.reason)
    .bind::<SqlUuid, _>(command.actor_id)
    .bind::<Text, _>(command.idempotency_key)
    .execute(conn)
    .await?;
    insert_ui_change(
        conn,
        command.household_id,
        command.transfer_id,
        revision,
        command.actor_id,
        Utc::now(),
        UiChangeDescriptor::new(event_type, "ledger", ["revision", "kind", "state"]),
    )
    .await?;
    let transfer = load_current(conn, command.household_id, command.transfer_id).await?;
    Ok(RevisionResult {
        transfer,
        replayed: false,
    })
}

async fn reverse_repayment_journal(
    conn: &mut AsyncPgConnection,
    command: &Revise,
    occurred_at: DateTime<Utc>,
) -> Result<(), Error> {
    use crate::journal_reversal::{self, Reversal};
    use bookkeeping_domain::JournalSourceKind;

    journal_reversal::reverse(
        conn,
        Reversal {
            household_id: command.household_id,
            source_id: command.transfer_id,
            actor_id: command.actor_id,
            occurred_at,
            now: Utc::now(),
            original_kind: JournalSourceKind::Transfer,
            reversal_kind: JournalSourceKind::RepaymentCancellation,
        },
    )
    .await
    .map_err(|error| match error {
        journal_reversal::Error::Database(error) => Error::Database(error),
        journal_reversal::Error::InvalidOriginal | journal_reversal::Error::Unbalanced => {
            Error::InvalidJournal
        }
    })?;
    Ok(())
}

async fn load_current(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    transfer_id: Uuid,
) -> Result<PersonalTransfer, Error> {
    sql_query(format!(
        "SELECT {FIELDS} FROM current_financial_transfers WHERE household_id = $1 AND id = $2",
    ))
    .bind::<SqlUuid, _>(household_id)
    .bind::<SqlUuid, _>(transfer_id)
    .get_result(conn)
    .await
    .optional()?
    .ok_or(Error::NotFound)
}

fn same_details(transfer: &PersonalTransfer, replacement: &Replacement) -> bool {
    transfer.kind == replacement.kind.stored()
        && transfer.from_member_id == replacement.from_member_id
        && transfer.to_member_id == replacement.to_member_id
        && transfer.amount_yen == replacement.amount_yen
        && transfer.occurred_at.timestamp_micros() == replacement.occurred_at.timestamp_micros()
        && transfer.description == replacement.description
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
