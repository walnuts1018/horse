use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_postgres::correct_purchase::{
    CorrectPurchasePersistenceError, CorrectPurchaseRequest, correct_purchase_in_transaction,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use diesel::{
    OptionalExtension, QueryableByName,
    result::Error as DieselError,
    sql_query,
    sql_types::{BigInt, Date, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use evidence_postgres::observation_ingestion::{self as observations, Principal};
use horse_postgres_common::{AsyncPgConnection, PgPool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    evidence_operations::EvidencePostgresOperations,
    evidence_workflows::map_correct_purchase_error,
    policy_settlement::PolicySettlementReferences,
    purchase_correction_approvals::{
        MAX_ACTIVE_PREVIEWS, SettlementMember, names, settlement_view,
    },
    settlement_query::live_outstanding,
};

const PREVIEW_KIND: &str = "statement_purchase_correction";

#[derive(Debug)]
pub enum Error {
    NotFound,
    Conflict,
    ObservationSuperseded,
    InvalidCorrection,
    PreviewLimit,
    Persistence,
    Simulated(Box<Summary>),
}

impl From<DieselError> for Error {
    fn from(error: DieselError) -> Self {
        if horse_postgres_common::is_retryable_serialization_or_deadlock(&error) {
            return Self::Conflict;
        }
        match error {
            DieselError::NotFound => Self::NotFound,
            DieselError::DatabaseError(diesel::result::DatabaseErrorKind::UniqueViolation, _) => {
                Self::Conflict
            }
            _ => Self::Persistence,
        }
    }
}

impl From<observations::Error> for Error {
    fn from(error: observations::Error) -> Self {
        match error {
            observations::Error::NotFound => Self::NotFound,
            observations::Error::Conflict => Self::Conflict,
            observations::Error::Database(error) => error.into(),
            _ => Self::Persistence,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Intent {
    pub purchase_id: Uuid,
    pub expected_purchase_revision: i64,
    pub observation_id: Uuid,
    pub expected_observation_version: String,
    pub reason: String,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Summary {
    pub purchase_id: Uuid,
    pub purchase_revision: i64,
    pub purchase_merchant: String,
    pub purchase_occurred_at: DateTime<Utc>,
    pub observation_id: Uuid,
    pub observation_version: String,
    pub source_document_id: Uuid,
    pub source_reference: String,
    pub reason: String,
    pub amount_delta_yen: i64,
    pub effective_period_start: NaiveDate,
    pub settlement_before: Settlement,
    pub settlement_after: Settlement,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Settlement {
    members: Vec<SettlementMember>,
    shared_carry_yen: i64,
    unknown_payer_yen: i64,
}

#[derive(Serialize)]
pub struct Preview {
    pub preview_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub summary: Summary,
}

#[derive(Serialize)]
pub struct Applied {
    pub correction_id: Uuid,
    pub summary: Summary,
}

#[derive(Deserialize, Serialize)]
struct Saved {
    kind: String,
    intent: Intent,
    summary: Summary,
    correction_id: Option<Uuid>,
}

#[derive(QueryableByName)]
struct Stored {
    #[diesel(sql_type = Jsonb)]
    payload: Value,
    #[diesel(sql_type = Nullable<Timestamptz>)]
    applied_at: Option<DateTime<Utc>>,
}

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[derive(QueryableByName)]
struct Purchase {
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    merchant: String,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct Correction {
    #[diesel(sql_type = BigInt)]
    amount_delta_yen: i64,
    #[diesel(sql_type = Date)]
    effective_period_start: NaiveDate,
}

pub async fn preview(
    pool: &PgPool,
    principal: Principal<'_>,
    intent: Intent,
) -> Result<Preview, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Persistence)?;
    conn.build_transaction()
        .serializable()
        .run(async |conn| {
            let joined_at = authorize(conn, &principal).await?;
            let household = principal.household_id;
            let member = principal.member_id;
            sql_query(
                "DELETE FROM purchase_correction_batch_previews
                   WHERE household_id=$1 AND member_id=$2 AND expires_at <= clock_timestamp()",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(member)
            .execute(conn)
            .await?;
            let active = sql_query(
                "SELECT count(*) AS count FROM purchase_correction_batch_previews
                   WHERE household_id=$1 AND member_id=$2 AND applied_at IS NULL",
            )
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(member)
            .get_result::<Count>(conn)
            .await?;
            if active.count >= MAX_ACTIVE_PREVIEWS {
                return Err(Error::PreviewLimit);
            }
            let preview_id = Uuid::new_v4();
            let result = conn
                .transaction::<(), Error, _>(async |savepoint| {
                    let (summary, _) = evaluate(savepoint, &principal, preview_id, &intent).await?;
                    // 訂正と本番の精算を同じ接続で評価し、試算中の仕訳と明細の照合は保存しない。
                    Err(Error::Simulated(Box::new(summary)))
                })
                .await;
            let summary = match result {
                Err(Error::Simulated(summary)) => *summary,
                Err(error) => return Err(error),
                Ok(()) => return Err(Error::Persistence),
            };
            let expires_at = Utc::now() + Duration::minutes(5);
            let saved = Saved {
                kind: PREVIEW_KIND.to_owned(),
                intent,
                summary,
                correction_id: None,
            };
            let payload = serde_json::to_value(&saved).map_err(|_| Error::Persistence)?;
            sql_query(
                "INSERT INTO purchase_correction_batch_previews
                   (id,household_id,member_id,membership_joined_at,expires_at,payload)
                   VALUES ($1,$2,$3,$4,$5,$6)",
            )
            .bind::<SqlUuid, _>(preview_id)
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(member)
            .bind::<Timestamptz, _>(joined_at)
            .bind::<Timestamptz, _>(expires_at)
            .bind::<Jsonb, _>(payload)
            .execute(conn)
            .await?;
            Ok(Preview {
                preview_id,
                expires_at,
                summary: saved.summary,
            })
        })
        .await
}

pub async fn apply(
    pool: &PgPool,
    principal: Principal<'_>,
    preview_id: Uuid,
    purchase_id: Uuid,
    observation_id: Uuid,
) -> Result<Applied, Error> {
    let mut conn = pool.get().await.map_err(|_| Error::Persistence)?;
    conn.build_transaction()
        .serializable()
        .run(async |conn| {
            let joined_at = authorize(conn, &principal).await?;
            let household = principal.household_id;
            let member = principal.member_id;
            let stored = sql_query(
                "SELECT payload,applied_at FROM purchase_correction_batch_previews
                WHERE id=$1 AND household_id=$2 AND member_id=$3 AND membership_joined_at=$4
                  AND payload->>'kind'=$5 AND expires_at > clock_timestamp() FOR UPDATE",
            )
            .bind::<SqlUuid, _>(preview_id)
            .bind::<SqlUuid, _>(household)
            .bind::<SqlUuid, _>(member)
            .bind::<Timestamptz, _>(joined_at)
            .bind::<Text, _>(PREVIEW_KIND)
            .get_result::<Stored>(conn)
            .await
            .optional()?
            .ok_or(Error::Conflict)?;
            let mut saved: Saved =
                serde_json::from_value(stored.payload).map_err(|_| Error::Persistence)?;
            if saved.intent.purchase_id != purchase_id
                || saved.intent.observation_id != observation_id
            {
                return Err(Error::Conflict);
            }
            if stored.applied_at.is_some() {
                return Ok(Applied {
                    summary: saved.summary,
                    correction_id: saved.correction_id.ok_or(Error::Persistence)?,
                });
            }
            let (summary, correction_id) =
                evaluate(conn, &principal, preview_id, &saved.intent).await?;
            if summary != saved.summary {
                return Err(Error::Conflict);
            }
            saved.correction_id = Some(correction_id);
            let payload = serde_json::to_value(saved).map_err(|_| Error::Persistence)?;
            let written = sql_query(
                "UPDATE purchase_correction_batch_previews
                SET applied_at=clock_timestamp(), payload=$2
                WHERE id=$1 AND applied_at IS NULL AND expires_at > clock_timestamp()",
            )
            .bind::<SqlUuid, _>(preview_id)
            .bind::<Jsonb, _>(payload)
            .execute(conn)
            .await?;
            if written != 1 {
                return Err(Error::Conflict);
            }
            Ok(Applied {
                correction_id,
                summary,
            })
        })
        .await
}

async fn authorize(
    conn: &mut AsyncPgConnection,
    principal: &Principal<'_>,
) -> Result<DateTime<Utc>, Error> {
    let household = principal.household_id;
    if !household_postgres::household_access::lock_household_for_update(conn, household).await? {
        return Err(Error::NotFound);
    }
    observations::authorize(conn, principal).await?;
    let (role, joined_at) = household_postgres::household_access::active_membership_for_share(
        conn,
        household,
        principal.member_id,
    )
    .await?
    .ok_or(Error::NotFound)?;
    horse_authorization::authorize(Some(&role), horse_authorization::Operation::FinancialData)
        .map_err(|_| Error::NotFound)?;
    Ok(joined_at)
}

async fn evaluate(
    conn: &mut AsyncPgConnection,
    principal: &Principal<'_>,
    preview_id: Uuid,
    intent: &Intent,
) -> Result<(Summary, Uuid), Error> {
    let household = principal.household_id;
    let purchase = sql_query(
        "SELECT merchant,occurred_at,revision FROM purchases
                              WHERE household_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(intent.purchase_id)
    .get_result::<Purchase>(conn)
    .await?;
    if purchase.revision != intent.expected_purchase_revision {
        return Err(Error::Conflict);
    }
    let source = observations::lock_reconciliation_source(
        conn,
        principal,
        intent.observation_id,
        &intent.expected_observation_version,
    )
    .await?;
    let members = names(conn, household).await?;
    let as_of = Utc::now();
    let mut policy = PolicySettlementReferences::new();
    let to_settlement =
        |value: bookkeeping_application::actual_settlement::ActualSettlement| Settlement {
            members: settlement_view(&value, &members),
            shared_carry_yen: value.shared_carry_yen,
            unknown_payer_yen: value.unknown_payer_yen,
        };
    let before = to_settlement(
        live_outstanding(conn, household, as_of)
            .await
            .map_err(|_| Error::Persistence)?,
    );
    let request_fingerprint = Sha256::digest(
        serde_json::to_vec(&json!([
            PREVIEW_KIND,
            preview_id,
            household,
            principal.member_id,
            intent
        ]))
        .map_err(|_| Error::Persistence)?,
    )
    .into();
    let result = correct_purchase_in_transaction(
        conn,
        CorrectPurchaseRequest {
            household_id: household.to_string(),
            actor_id: principal.member_id.to_string(),
            purchase_id: intent.purchase_id.to_string(),
            item_id: None,
            amount_delta_yen: None,
            reason: intent.reason.clone(),
            allocations: Vec::new(),
            payments: Vec::new(),
            idempotency_key: format!("mcp-statement-correction:{preview_id}"),
            request_fingerprint,
            source_document_id: Some(source.document_id.to_string()),
            source_reference: Some(source.source_reference.clone()),
        },
        &EvidencePostgresOperations,
        &mut policy,
        Some(intent.observation_id),
    )
    .await
    .map_err(|error| {
        if let CorrectPurchasePersistenceError::Database(error) = error {
            return Error::from(error);
        }
        if matches!(
            error,
            CorrectPurchasePersistenceError::StatementObservationSuperseded
        ) {
            return Error::ObservationSuperseded;
        }
        match map_correct_purchase_error(error) {
            WorkflowFailure::NotFound => Error::NotFound,
            WorkflowFailure::Conflict => Error::Conflict,
            WorkflowFailure::Decision(_) => Error::InvalidCorrection,
            WorkflowFailure::Infrastructure(_) => Error::Persistence,
        }
    })?;
    let id = Uuid::parse_str(&result.correction_id).map_err(|_| Error::Persistence)?;
    let correction = sql_query(
        "SELECT amount_delta_yen,effective_period_start FROM purchase_corrections
                                 WHERE household_id=$1 AND purchase_id=$2 AND id=$3",
    )
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(intent.purchase_id)
    .bind::<SqlUuid, _>(id)
    .get_result::<Correction>(conn)
    .await?;
    let after = to_settlement(
        live_outstanding(conn, household, as_of)
            .await
            .map_err(|_| Error::Persistence)?,
    );
    Ok((
        Summary {
            purchase_id: intent.purchase_id,
            purchase_revision: purchase.revision,
            purchase_merchant: purchase.merchant,
            purchase_occurred_at: purchase.occurred_at,
            observation_id: intent.observation_id,
            observation_version: intent.expected_observation_version.clone(),
            source_document_id: source.document_id,
            source_reference: source.source_reference,
            reason: intent.reason.clone(),
            amount_delta_yen: correction.amount_delta_yen,
            effective_period_start: correction.effective_period_start,
            settlement_before: before,
            settlement_after: after,
        },
        id,
    ))
}
