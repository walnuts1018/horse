use bookkeeping_application::workflow_failure::WorkflowFailure;
use chrono::{DateTime, Utc};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, QueryableByName, sql_query,
    sql_types::{BigInt, Binary, Jsonb, Text, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TransactionError, with_serializable_transaction,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    purchase_correction_approvals::{
        CorrectionBlock, eligible, replacement_block, selective_patch,
    },
    recorded_purchase_adjustment::{
        ProposedAdjustment, adjustment_patch, plan_proposed_adjustment,
    },
    schema::public::{categories, purchase_items, purchases},
};

pub struct CorrectionProposalInput {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub purchase_id: Uuid,
    pub expected_revision: i64,
    pub idempotency_key: String,
    pub reason: String,
    pub proposed: Value,
    pub member_ids: Vec<Uuid>,
    pub category_ids: Vec<Uuid>,
    pub item_ids: Vec<Uuid>,
}

#[derive(Debug)]
pub enum CorrectionProposalError {
    NotFound,
    InvalidReference,
    Blocked(CorrectionBlock),
    Conflict,
    Persistence,
}

#[derive(QueryableByName)]
struct Saved {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    base_revision: i64,
    #[diesel(sql_type = Text)]
    reason: String,
    #[diesel(sql_type = Jsonb)]
    proposed: Value,
}

#[derive(QueryableByName)]
struct Snapshot {
    #[diesel(sql_type = Jsonb)]
    previous: Value,
}

type TxError = TransactionError<CorrectionProposalError>;

#[derive(Clone, Copy)]
pub struct ProposalActor {
    pub household_id: Uuid,
    pub member_id: Uuid,
}

pub const MAX_BATCH_PROPOSALS: usize = 100;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct BatchProposal {
    pub purchase_id: Uuid,
    pub proposal_id: Uuid,
}

#[derive(Debug)]
pub struct BatchProposalError {
    pub index: Option<usize>,
    pub error: CorrectionProposalError,
}

struct IndexedError {
    index: Option<usize>,
    error: CorrectionProposalError,
}
type BatchTxError = TransactionError<IndexedError>;

fn with_index(error: TxError, index: Option<usize>) -> BatchTxError {
    match error {
        TransactionError::Database(error) => TransactionError::Database(error),
        TransactionError::Pool(error) => TransactionError::Pool(error),
        TransactionError::Workflow(error) => {
            TransactionError::Workflow(IndexedError { index, error })
        }
    }
}

#[derive(QueryableByName)]
struct SavedBatch {
    #[diesel(sql_type = Binary)]
    request_fingerprint: Vec<u8>,
    #[diesel(sql_type = Jsonb)]
    proposals: Value,
}

async fn authorize_proposer(
    conn: &mut AsyncPgConnection,
    actor: ProposalActor,
) -> Result<(), TxError> {
    let not_found = || TransactionError::Workflow(CorrectionProposalError::NotFound);
    if !household_postgres::household_access::lock_household_for_share(conn, actor.household_id)
        .await?
    {
        return Err(not_found());
    }
    let (role, _) = household_postgres::household_access::active_membership_for_share(
        conn,
        actor.household_id,
        actor.member_id,
    )
    .await?
    .ok_or_else(not_found)?;
    authorize(Some(&role), Operation::FinancialData).map_err(|_| not_found())?;
    Ok(())
}

async fn load_batch(
    conn: &mut AsyncPgConnection,
    actor: ProposalActor,
    key: &str,
    fingerprint: &[u8; 32],
) -> Result<Option<Vec<BatchProposal>>, TxError> {
    let row = sql_query(
        "
        SELECT request_fingerprint, proposals
        FROM mcp_purchase_correction_proposal_batches
        WHERE household_id = $1 AND proposed_by = $2 AND idempotency_key = $3
    ",
    )
    .bind::<SqlUuid, _>(actor.household_id)
    .bind::<SqlUuid, _>(actor.member_id)
    .bind::<Text, _>(key)
    .get_result::<SavedBatch>(conn)
    .await
    .optional()?;
    row.map(|row| {
        if row.request_fingerprint.as_slice() != fingerprint.as_slice() {
            return Err(TransactionError::Workflow(
                CorrectionProposalError::Conflict,
            ));
        }
        serde_json::from_value(row.proposals)
            .map_err(|_| TransactionError::Workflow(CorrectionProposalError::Persistence))
    })
    .transpose()
}

pub async fn find_batch(
    pool: &PgPool,
    actor: ProposalActor,
    key: String,
    fingerprint: [u8; 32],
) -> Result<Option<Vec<BatchProposal>>, CorrectionProposalError> {
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_proposer(conn, actor).await?;
            load_batch(conn, actor, &key, &fingerprint).await
        })
    })
    .await
    .map_err(proposal_error)
}

pub async fn record_batch(
    pool: &PgPool,
    actor: ProposalActor,
    key: String,
    fingerprint: [u8; 32],
    inputs: Vec<CorrectionProposalInput>,
) -> Result<Vec<BatchProposal>, BatchProposalError> {
    if !(1..=MAX_BATCH_PROPOSALS).contains(&inputs.len())
        || !(1..=200).contains(&key.len())
        || key.trim() != key
        || key.chars().any(char::is_control)
    {
        return Err(BatchProposalError {
            index: None,
            error: CorrectionProposalError::InvalidReference,
        });
    }
    let request_len = inputs.len();
    let mut inputs = inputs.into_iter().enumerate().collect::<Vec<_>>();
    inputs.sort_unstable_by_key(|(_, input)| input.purchase_id);
    for (index, input) in &inputs {
        if input.household_id != actor.household_id || input.actor_id != actor.member_id {
            return Err(BatchProposalError {
                index: Some(*index),
                error: CorrectionProposalError::NotFound,
            });
        }
    }
    if let Some(pair) = inputs
        .windows(2)
        .find(|pair| pair[0].1.purchase_id == pair[1].1.purchase_id)
    {
        return Err(BatchProposalError {
            index: Some(pair[0].0.max(pair[1].0)),
            error: CorrectionProposalError::InvalidReference,
        });
    }
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_proposer(conn, actor)
                .await
                .map_err(|error| with_index(error, None))?;
            if let Some(saved) = load_batch(conn, actor, &key, &fingerprint)
                .await
                .map_err(|error| with_index(error, None))?
            {
                return Ok(saved);
            }

            let batch_id = Uuid::now_v7();
            let mut proposals = vec![None; request_len];
            // 同じ購入の組み合わせを別順序で指定したリクエストも、購入を同じ順序でロックする。
            for (index, mut input) in inputs {
                input.idempotency_key = format!("batch-correction/{batch_id}/{index}");
                let purchase_id = input.purchase_id;
                let proposal_id = record_one(conn, input)
                    .await
                    .map_err(|error| with_index(error, Some(index)))?;
                proposals[index] = Some(BatchProposal {
                    purchase_id,
                    proposal_id,
                });
            }
            let proposals = proposals.into_iter().flatten().collect::<Vec<_>>();
            let payload = serde_json::to_value(&proposals).map_err(|_| {
                TransactionError::Workflow(IndexedError {
                    index: None,
                    error: CorrectionProposalError::Persistence,
                })
            })?;
            sql_query(
                "
            INSERT INTO mcp_purchase_correction_proposal_batches
                (household_id, proposed_by, idempotency_key, request_fingerprint, proposals)
            VALUES ($1,$2,$3,$4,$5)
        ",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<Text, _>(&key)
            .bind::<Binary, _>(fingerprint.as_slice())
            .bind::<Jsonb, _>(payload)
            .execute(conn)
            .await?;
            Ok(proposals)
        })
    })
    .await
    .map_err(|error| match error {
        TransactionError::Workflow(IndexedError { index, error }) => {
            BatchProposalError { index, error }
        }
        TransactionError::Database(error) => BatchProposalError {
            index: None,
            error: proposal_error(TransactionError::Database(error)),
        },
        TransactionError::Pool(_) => BatchProposalError {
            index: None,
            error: CorrectionProposalError::Persistence,
        },
    })
}

pub async fn record(
    pool: &PgPool,
    input: CorrectionProposalInput,
) -> Result<Uuid, CorrectionProposalError> {
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_proposer(
                conn,
                ProposalActor {
                    household_id: input.household_id,
                    member_id: input.actor_id,
                },
            )
            .await?;
            record_one(conn, input).await
        })
    })
    .await
    .map_err(proposal_error)
}

async fn record_one(
    conn: &mut AsyncPgConnection,
    input: CorrectionProposalInput,
) -> Result<Uuid, TxError> {
    let not_found = || TransactionError::Workflow(CorrectionProposalError::NotFound);
    let invalid = || TransactionError::Workflow(CorrectionProposalError::InvalidReference);
    let conflict = || TransactionError::Workflow(CorrectionProposalError::Conflict);
    let existing = sql_query(
        "SELECT id, purchase_id, base_revision, reason, proposed
         FROM mcp_purchase_correction_proposals
         WHERE household_id = $1 AND proposed_by = $2 AND idempotency_key = $3",
    )
    .bind::<SqlUuid, _>(input.household_id)
    .bind::<SqlUuid, _>(input.actor_id)
    .bind::<Text, _>(&input.idempotency_key)
    .get_result::<Saved>(conn)
    .await
    .optional()?;
    if let Some(existing) = existing {
        return if existing.purchase_id == input.purchase_id
            && existing.base_revision == input.expected_revision
            && existing.reason == input.reason
            && existing.proposed == input.proposed
        {
            Ok(existing.id)
        } else {
            Err(conflict())
        };
    }
    let (status, review_status, revision, occurred_at) = purchases::table
        .filter(purchases::household_id.eq(input.household_id))
        .filter(purchases::id.eq(input.purchase_id))
        .for_update()
        .select((
            purchases::status,
            purchases::review_status,
            purchases::revision,
            purchases::occurred_at,
        ))
        .first::<(String, String, i64, DateTime<Utc>)>(conn)
        .await
        .optional()?
        .ok_or_else(not_found)?;
    if status != "POSTED" || review_status != "confirmed" || revision != input.expected_revision {
        return Err(conflict());
    }
    let blocked = |reason| TransactionError::Workflow(CorrectionProposalError::Blocked(reason));
    let eligibility = eligible(conn, input.household_id, input.purchase_id).await?;
    if let Some(patch) = adjustment_patch(&input.proposed) {
        if let Some(reason) = eligibility.block_for_selective(true) {
            return Err(blocked(reason));
        }
        if !(1..=500).contains(&input.reason.chars().count())
            || input.reason.trim() != input.reason
            || input.reason.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        let patch = patch.map_err(|_| invalid())?;
        let failure = match &patch {
            ProposedAdjustment::Burden(_) => CorrectionBlock::EffectiveBurden,
            ProposedAdjustment::Effective(_) => CorrectionBlock::EffectiveAdjustment,
        };
        plan_proposed_adjustment(
            conn,
            input.household_id,
            input.purchase_id,
            occurred_at,
            Utc::now(),
            patch,
        )
        .await
        .map_err(|error| match error {
            TransactionError::Workflow(WorkflowFailure::NotFound) => not_found(),
            TransactionError::Workflow(WorkflowFailure::Conflict) => conflict(),
            TransactionError::Workflow(WorkflowFailure::Decision(_)) => blocked(failure),
            TransactionError::Workflow(WorkflowFailure::Infrastructure(_)) => {
                TransactionError::Workflow(CorrectionProposalError::Persistence)
            }
            TransactionError::Database(error) => TransactionError::Database(error),
            TransactionError::Pool(error) => TransactionError::Pool(error),
        })?;
    } else if let Some(patch) = selective_patch(&input.proposed) {
        let patch = patch.map_err(|_| invalid())?;
        let preserves_adjustments = patch.preserves_recorded_adjustments(occurred_at);
        let web_time_only =
            input.proposed.get("webTimeOnly").and_then(Value::as_bool) == Some(true);
        if web_time_only && !preserves_adjustments {
            return Err(blocked(CorrectionBlock::ReplacementDate));
        }
        let time_only = input.proposed.get("mcpTimePatch").is_some() || web_time_only;
        if let Some(reason) = eligibility.block_for_selective(preserves_adjustments) {
            return Err(blocked(reason));
        }
        let cancellation = input.proposed.get("mcpCancelPatch");
        let web_field_batch =
            input.proposed.get("webFieldBatch").and_then(Value::as_bool) == Some(true);
        // 一括の項目訂正では事前に明細を個別確認しないため、全件を同じトランザクションで検証する。
        if time_only || cancellation.is_some() || web_field_batch {
            if cancellation.is_some_and(|value| value != &serde_json::json!({"cancel":true})) {
                return Err(invalid());
            }
            use crate::selective_purchase_correction::{Error as PatchError, plan};
            plan(
                conn,
                input.household_id,
                input.purchase_id,
                revision,
                &patch,
                Utc::now(),
            )
            .await
            .map_err(|error| match error {
                TransactionError::Workflow(PatchError::Persistence) => {
                    TransactionError::Workflow(CorrectionProposalError::Persistence)
                }
                TransactionError::Workflow(PatchError::NotFound) => not_found(),
                TransactionError::Workflow(PatchError::Conflict) => conflict(),
                TransactionError::Workflow(PatchError::Blocked(reason)) => blocked(reason),
                TransactionError::Workflow(PatchError::CancellationUnavailable) => {
                    blocked(CorrectionBlock::CancellationUnavailable)
                }
                TransactionError::Workflow(_) => invalid(),
                TransactionError::Database(error) => TransactionError::Database(error),
                TransactionError::Pool(error) => TransactionError::Pool(error),
            })?;
        }
    } else {
        if let Some(reason) = eligibility.block() {
            return Err(blocked(reason));
        }
        let next = input
            .proposed
            .get("occurredAt")
            .and_then(Value::as_str)
            .and_then(|time| DateTime::parse_from_rfc3339(time).ok())
            .map(|time| time.with_timezone(&Utc))
            .ok_or_else(invalid)?;
        let unknown_payer = input
            .proposed
            .pointer("/recording/payer/kind")
            .and_then(Value::as_str)
            == Some("UNKNOWN");
        if let Some(reason) = replacement_block(occurred_at, next, unknown_payer, Utc::now()) {
            return Err(blocked(reason));
        }
    }
    let active = household_postgres::household_access::member_ids_for_household(
        conn,
        input.household_id,
        &input.member_ids,
        true,
        false,
    )
    .await?;
    if active.len() != input.member_ids.len() {
        return Err(invalid());
    }
    let category_count = categories::table
        .filter(categories::household_id.eq(input.household_id))
        .filter(categories::id.eq_any(&input.category_ids))
        .count()
        .get_result::<i64>(conn)
        .await?;
    let item_count = purchase_items::table
        .filter(purchase_items::household_id.eq(input.household_id))
        .filter(purchase_items::purchase_id.eq(input.purchase_id))
        .filter(purchase_items::id.eq_any(&input.item_ids))
        .count()
        .get_result::<i64>(conn)
        .await?;
    if usize::try_from(category_count).ok() != Some(input.category_ids.len())
        || usize::try_from(item_count).ok() != Some(input.item_ids.len())
    {
        return Err(invalid());
    }
    // 訂正案を読み返したときに元の版が変わっている場合も比較できるよう、提示時の値を別に保存する。
    let snapshot = sql_query(
        r"
        SELECT jsonb_build_object(
            'merchant', p.merchant, 'occurred_at', p.occurred_at, 'date_precision', p.date_precision,
            'recorded_adjustments', COALESCE((
                SELECT jsonb_agg(jsonb_build_object('id', a.id, 'occurred_at', a.occurred_at,
                    'amount_delta_yen', a.amount_delta_yen, 'reason', a.reason)
                    ORDER BY a.occurred_at, a.id)
                FROM recorded_purchase_adjustments a
                WHERE a.household_id = p.household_id AND a.purchase_id = p.id
            ), '[]'::jsonb),
            'payer', CASE WHEN payer.kind IS NOT NULL THEN
                jsonb_build_object('kind', payer.kind, 'member_id', payer.member_id) ELSE NULL END,
            'items', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'item_id', i.id, 'name', i.name, 'amount_yen', i.amount_yen, 'category_id', i.category_id,
                    'member_allocations', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object('member_id', a.member_id, 'weight', a.weight,
                                                           'amount_yen', a.amount_yen) ORDER BY a.member_id)
                        FROM purchase_item_member_allocations a
                        WHERE a.household_id = i.household_id AND a.purchase_id = i.purchase_id AND a.item_id = i.id
                    ), '[]'::jsonb)
                ) ORDER BY i.created_at, i.id)
                FROM purchase_items i WHERE i.household_id = p.household_id AND i.purchase_id = p.id
            ), '[]'::jsonb)
        ) AS previous
        FROM purchases p LEFT JOIN purchase_payers payer
          ON payer.household_id = p.household_id AND payer.purchase_id = p.id
        WHERE p.household_id = $1 AND p.id = $2
        ",
    )
    .bind::<SqlUuid, _>(input.household_id)
    .bind::<SqlUuid, _>(input.purchase_id)
    .get_result::<Snapshot>(conn).await?.previous;
    let id = Uuid::now_v7();
    let shared = input.proposed.get("webPatch").is_none();
    sql_query(
        "INSERT INTO mcp_purchase_correction_proposals
         (id, household_id, purchase_id, proposed_by, base_revision, idempotency_key, reason, previous, proposed)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind::<SqlUuid, _>(id)
    .bind::<SqlUuid, _>(input.household_id)
    .bind::<SqlUuid, _>(input.purchase_id)
    .bind::<SqlUuid, _>(input.actor_id)
    .bind::<BigInt, _>(input.expected_revision)
    .bind::<Text, _>(input.idempotency_key)
    .bind::<Text, _>(input.reason)
    .bind::<Jsonb, _>(snapshot)
    .bind::<Jsonb, _>(input.proposed)
    .execute(conn).await?;
    if shared {
        sql_query(
            "UPDATE mcp_purchase_correction_proposals
             SET superseded_by = $3
             WHERE household_id = $1 AND purchase_id = $2 AND id <> $3
               AND approval IS NULL AND superseded_by IS NULL AND withdrawn_at IS NULL
               AND NOT (proposed ? 'webPatch')",
        )
        .bind::<SqlUuid, _>(input.household_id)
        .bind::<SqlUuid, _>(input.purchase_id)
        .bind::<SqlUuid, _>(id)
        .execute(conn)
        .await?;
    }
    Ok(id)
}

fn proposal_error(error: TxError) -> CorrectionProposalError {
    match error {
        TransactionError::Workflow(error) => error,
        TransactionError::Database(error)
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error)
                || horse_postgres_common::is_unique_violation(&error) =>
        {
            CorrectionProposalError::Conflict
        }
        _ => CorrectionProposalError::Persistence,
    }
}
