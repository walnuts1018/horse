use std::collections::{BTreeMap, BTreeSet};

use bookkeeping_application::{
    actual_settlement::ActualSettlement, simple_purchase::EditPendingPurchase,
    workflow_failure::WorkflowFailure,
};
use chrono::{DateTime, Utc};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{Array, BigInt, Bool, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TOKYO_OFFSET, TransactionError, with_serializable_transaction,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    purchase_merge::UNAPPLIED_SHARED_PROPOSAL_OUTSIDE_MERGE,
    recorded_purchase_adjustment::{
        AdjustmentApproval, ProposedAdjustment, RecordedAdjustment, adjustment_patch,
        apply_recorded_adjustment, plan_proposed_adjustment,
    },
};

pub const MAX_PROPOSALS: usize = 100;
pub(crate) const MAX_ACTIVE_PREVIEWS: i64 = 10;

#[derive(Clone, Copy)]
pub struct Actor {
    pub household_id: Uuid,
    pub member_id: Uuid,
}

pub type BuildReplacement = fn(Actor, Uuid, i64, Uuid, Value) -> Option<EditPendingPurchase>;

#[derive(Debug)]
pub enum Error {
    InvalidInput,
    Forbidden,
    Conflict,
    Persistence,
}

type TxError = TransactionError<Exit>;
enum Exit {
    Failure(Error),
    Simulated(Box<Preview>),
}

fn fail(error: Error) -> TxError {
    TransactionError::Workflow(Exit::Failure(error))
}

fn finish(error: TxError) -> Error {
    match error {
        TransactionError::Workflow(Exit::Failure(error)) => error,
        TransactionError::Database(error)
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error) =>
        {
            Error::Conflict
        }
        _ => Error::Persistence,
    }
}

#[derive(QueryableByName)]
struct Proposal {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = SqlUuid)]
    proposed_by: Uuid,
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    base_revision: i64,
    #[diesel(sql_type = BigInt)]
    current_revision: i64,
    #[diesel(sql_type = Text)]
    merchant: String,
    #[diesel(sql_type = Timestamptz)]
    occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    reason: String,
    #[diesel(sql_type = Jsonb)]
    previous: Value,
    #[diesel(sql_type = Jsonb)]
    proposed: Value,
    #[diesel(sql_type = Bool)]
    applied: bool,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    superseded_by: Option<Uuid>,
    #[diesel(sql_type = Nullable<Timestamptz>)]
    withdrawn_at: Option<DateTime<Utc>>,
    #[diesel(sql_type = Bool)]
    confirmed: bool,
    #[diesel(sql_type = Timestamptz)]
    created_at: DateTime<Utc>,
}

fn proposal_status(row: &Proposal) -> &'static str {
    if row.applied {
        "applied"
    } else if row.superseded_by.is_some() {
        "superseded"
    } else if row.withdrawn_at.is_some() {
        "withdrawn"
    } else if row.base_revision != row.current_revision || !row.confirmed {
        "stale"
    } else {
        "pending"
    }
}

const SELECT_PROPOSALS: &str = "
SELECT q.id, q.proposed_by, q.purchase_id, q.base_revision, p.revision AS current_revision,
       p.merchant, p.occurred_at, q.reason, q.previous, q.proposed, q.created_at,
       (q.approval IS NOT NULL) AS applied, q.superseded_by, q.withdrawn_at,
       (p.status = 'POSTED' AND p.review_status = 'confirmed') AS confirmed
FROM mcp_purchase_correction_proposals q
JOIN purchases p ON p.household_id = q.household_id AND p.id = q.purchase_id
WHERE q.household_id = $1";

#[derive(Serialize)]
pub struct ProposalList {
    pub proposals: Vec<ProposalView>,
    pub next_cursor: Option<Uuid>,
}

#[derive(Serialize)]
pub struct ProposalView {
    id: Uuid,
    pub purchase_id: Uuid,
    base_revision: i64,
    current_revision: i64,
    merchant: String,
    reason: String,
    previous: Value,
    proposed: Value,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    superseded_by: Option<Uuid>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub preview_id: Option<Uuid>,
    pub expires_at: Option<DateTime<Utc>>,
    pub conflicts: Vec<ProposalConflict>,
    pub changes: Vec<Change>,
    pub settlement_before: Vec<SettlementMember>,
    pub settlement_after: Vec<SettlementMember>,
    pub shared_before_yen: i64,
    pub shared_after_yen: i64,
    pub unknown_before_yen: i64,
    pub unknown_after_yen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalConflict {
    pub proposal_id: Uuid,
    pub purchase_id: Uuid,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub proposal_ids: Vec<Uuid>,
    pub purchase_id: Uuid,
    pub before_yen: i64,
    pub after_yen: i64,
    pub merchant: String,
    pub before_occurred_at: DateTime<Utc>,
    pub after_occurred_at: DateTime<Utc>,
    previous: Value,
    proposed: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementMember {
    member_id: String,
    display_name: String,
    amount_yen: i64,
    burden_yen: i64,
    personal_payments_yen: i64,
}

#[derive(QueryableByName)]
struct StateSnapshot {
    #[diesel(sql_type = Jsonb)]
    prior: Value,
}

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[derive(QueryableByName)]
struct Stored {
    #[diesel(sql_type = Jsonb)]
    payload: Value,
    #[diesel(sql_type = Nullable<Timestamptz>)]
    applied_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, Deserialize)]
struct Approval {
    ids: Vec<Uuid>,
    preview: Preview,
}

async fn authorize_actor(
    conn: &mut AsyncPgConnection,
    actor: Actor,
) -> Result<DateTime<Utc>, TxError> {
    if !household_postgres::household_access::lock_household_for_share(conn, actor.household_id)
        .await?
    {
        return Err(fail(Error::Forbidden));
    }
    let (role, joined_at) = household_postgres::household_access::active_membership_for_share(
        conn,
        actor.household_id,
        actor.member_id,
    )
    .await?
    .ok_or_else(|| fail(Error::Forbidden))?;
    authorize(Some(&role), Operation::FinancialData).map_err(|_| fail(Error::Forbidden))?;
    Ok(joined_at)
}

fn sorted_ids(mut ids: Vec<Uuid>) -> Result<Vec<Uuid>, Error> {
    if ids.is_empty() || ids.len() > MAX_PROPOSALS {
        return Err(Error::InvalidInput);
    }
    ids.sort_unstable();
    if ids.as_slice().first().is_some_and(Uuid::is_nil)
        || ids.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(Error::InvalidInput);
    }
    Ok(ids)
}

pub async fn list(
    pool: &PgPool,
    actor: Actor,
    limit: usize,
    after: Option<Uuid>,
) -> Result<ProposalList, Error> {
    if !(1..=MAX_PROPOSALS).contains(&limit) {
        return Err(Error::InvalidInput);
    }
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_actor(conn, actor).await?;
            let mut rows = sql_query(format!(
                "{SELECT_PROPOSALS}
             AND {UNAPPLIED_SHARED_PROPOSAL_OUTSIDE_MERGE} AND q.withdrawn_at IS NULL
             AND ($2::uuid IS NULL OR q.id > $2)
             ORDER BY q.id LIMIT $3"
            ))
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<Nullable<SqlUuid>, _>(after)
            .bind::<BigInt, _>((limit + 1) as i64)
            .load::<Proposal>(conn)
            .await?;
            let next_cursor = if rows.len() > limit {
                rows.pop();
                rows.last().map(|row| row.id)
            } else {
                None
            };
            Ok(ProposalList {
                proposals: rows
                    .into_iter()
                    .map(|row| {
                        let status = proposal_status(&row);
                        let mut proposed = row.proposed;
                        if let Some(item) = proposed.get("itemCancellationPatch")
                            && let Some(items) = row.previous["items"].as_array()
                            && let Some(original) = items.iter().find(|value| &value["item_id"] == item)
                        {
                            proposed["cancelledItem"] = json!({
                                "id": item, "name":original["name"], "amountYen":original["amount_yen"],
                            });
                        }
                        ProposalView {
                            id: row.id,
                            purchase_id: row.purchase_id,
                            base_revision: row.base_revision,
                            current_revision: row.current_revision,
                            merchant: row.merchant,
                            reason: row.reason,
                            previous: row.previous,
                            proposed,
                            status,
                            superseded_by: row.superseded_by,
                            created_at: row.created_at,
                        }
                    })
                    .collect(),
                next_cursor,
            })
        })
    })
    .await
    .map_err(finish)
}

#[derive(QueryableByName)]
struct WithdrawalTarget {
    #[diesel(sql_type = SqlUuid)]
    purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    base_revision: i64,
    #[diesel(sql_type = BigInt)]
    current_revision: i64,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    superseded_by: Option<Uuid>,
    #[diesel(sql_type = Nullable<Timestamptz>)]
    withdrawn_at: Option<DateTime<Utc>>,
    #[diesel(sql_type = Nullable<SqlUuid>)]
    withdrawn_by: Option<Uuid>,
    #[diesel(sql_type = Nullable<BigInt>)]
    withdrawn_purchase_revision: Option<i64>,
}

pub struct Withdrawal {
    pub purchase_id: Uuid,
    pub withdrawn_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct WithdrawnAt {
    #[diesel(sql_type = Timestamptz)]
    withdrawn_at: DateTime<Utc>,
}

pub async fn withdraw(
    pool: &PgPool,
    actor: Actor,
    proposal_id: Uuid,
    expected_base_revision: i64,
    expected_current_revision: i64,
) -> Result<Withdrawal, Error> {
    if proposal_id.is_nil() || expected_base_revision < 1 || expected_current_revision < 1 {
        return Err(Error::InvalidInput);
    }
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_actor(conn, actor).await?;
            // 取り下げと適用が同時に実行されると片方の結果が先に確定するため、適用時と同じ会計・提案行をロックして状態を確認する。
            let target = sql_query(format!(
                "SELECT q.purchase_id, q.base_revision, p.revision AS current_revision,
                        q.superseded_by, q.withdrawn_at, q.withdrawn_by, q.withdrawn_purchase_revision
                 FROM mcp_purchase_correction_proposals q
                 JOIN purchases p ON p.household_id = q.household_id AND p.id = q.purchase_id
                 WHERE q.household_id = $1 AND q.id = $2
                   AND {UNAPPLIED_SHARED_PROPOSAL_OUTSIDE_MERGE}
                 FOR UPDATE OF p, q"
            ))
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(proposal_id)
            .get_result::<WithdrawalTarget>(conn)
            .await
            .optional()?
            .ok_or_else(|| fail(Error::Forbidden))?;
            if target.base_revision != expected_base_revision || target.superseded_by.is_some() {
                return Err(fail(Error::Conflict));
            }
            if let Some(withdrawn_at) = target.withdrawn_at {
                if target.withdrawn_by == Some(actor.member_id)
                    && target.withdrawn_purchase_revision == Some(expected_current_revision)
                {
                    return Ok(Withdrawal {
                        purchase_id: target.purchase_id,
                        withdrawn_at,
                    });
                }
                return Err(fail(Error::Conflict));
            }
            if target.current_revision != expected_current_revision {
                return Err(fail(Error::Conflict));
            }
            let result = sql_query(
                "UPDATE mcp_purchase_correction_proposals
                 SET withdrawn_at = clock_timestamp(), withdrawn_by = $3,
                     withdrawn_purchase_revision = $4
                 WHERE household_id = $1 AND id = $2
                 RETURNING withdrawn_at",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(proposal_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<BigInt, _>(expected_current_revision)
            .get_result::<WithdrawnAt>(conn)
            .await?;
            Ok(Withdrawal {
                purchase_id: target.purchase_id,
                withdrawn_at: result.withdrawn_at,
            })
        })
    })
    .await
    .map_err(finish)
}

pub async fn preview(
    pool: &PgPool,
    actor: Actor,
    ids: Vec<Uuid>,
    build: BuildReplacement,
) -> Result<Preview, Error> {
    let ids = sorted_ids(ids)?;
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            let joined_at = authorize_actor(conn, actor).await?;
            sql_query(
                "DELETE FROM purchase_correction_batch_previews
                   WHERE household_id = $1 AND member_id = $2 AND expires_at <= clock_timestamp()",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .execute(conn)
            .await?;
            let count = sql_query(
                "SELECT count(*) AS count FROM purchase_correction_batch_previews
                               WHERE household_id = $1 AND member_id = $2 AND applied_at IS NULL",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .get_result::<Count>(conn)
            .await?
            .count;
            if count >= MAX_ACTIVE_PREVIEWS {
                return Err(fail(Error::Conflict));
            }
            let id = Uuid::new_v4();
            let mut preview = match conn
                .transaction::<(), TxError, _>(async |conn| {
                    let summary = evaluate(conn, actor, &ids, id, build).await?;
                    // 同じ記録操作で精算差を算出し、プレビューでは全変更をセーブポイントへ戻す。
                    Err(TransactionError::Workflow(Exit::Simulated(Box::new(
                        summary,
                    ))))
                })
                .await
            {
                Err(TransactionError::Workflow(Exit::Simulated(summary))) => *summary,
                Err(error) => return Err(error),
                Ok(()) => return Err(fail(Error::Persistence)),
            };
            if preview.conflicts.is_empty() {
                let expiry = Utc::now() + chrono::Duration::minutes(5);
                preview.preview_id = Some(id);
                preview.expires_at = Some(expiry);
                let payload = serde_json::to_value(Approval {
                    ids,
                    preview: preview.clone(),
                })
                .map_err(|_| fail(Error::Persistence))?;
                sql_query(
                    "INSERT INTO purchase_correction_batch_previews
                       (id, household_id, member_id, membership_joined_at, expires_at, payload)
                       VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind::<SqlUuid, _>(id)
                .bind::<SqlUuid, _>(actor.household_id)
                .bind::<SqlUuid, _>(actor.member_id)
                .bind::<Timestamptz, _>(joined_at)
                .bind::<Timestamptz, _>(expiry)
                .bind::<Jsonb, _>(payload)
                .execute(conn)
                .await?;
            }
            Ok(preview)
        })
    })
    .await
    .map_err(finish)
}

pub async fn apply(
    pool: &PgPool,
    actor: Actor,
    id: Uuid,
    ids: Vec<Uuid>,
    build: BuildReplacement,
) -> Result<Preview, Error> {
    let ids = sorted_ids(ids)?;
    with_serializable_transaction(pool, move |conn| Box::pin(async move {
        let joined_at = authorize_actor(conn, actor).await?;
        let stored = sql_query("SELECT payload, applied_at FROM purchase_correction_batch_previews
                                WHERE household_id = $1 AND member_id = $2
                                  AND membership_joined_at = $3 AND id = $4
                                  AND expires_at > clock_timestamp() AND payload ? 'ids' FOR UPDATE")
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<Timestamptz, _>(joined_at)
            .bind::<SqlUuid, _>(id)
            .get_result::<Stored>(conn).await.optional()?.ok_or_else(|| fail(Error::Conflict))?;
        let saved = serde_json::from_value::<Approval>(stored.payload)
            .map_err(|_| fail(Error::Persistence))?;
        if saved.ids != ids {
            return Err(fail(Error::Conflict));
        }
        if stored.applied_at.is_some() {
            return Ok(saved.preview);
        }
        let mut result = evaluate(conn, actor, &ids, id, build).await?;
        result.preview_id = saved.preview.preview_id;
        result.expires_at = saved.preview.expires_at;
        if result != saved.preview {
            return Err(fail(Error::Conflict));
        }
        sql_query("UPDATE purchase_correction_batch_previews SET applied_at = clock_timestamp() WHERE id = $1")
            .bind::<SqlUuid, _>(id).execute(conn).await?;
        Ok(result)
    })).await.map_err(finish)
}

#[derive(Clone, Copy, Debug)]
pub enum CorrectionBlock {
    RecordedAdjustments,
    LegacyAccounting,
    UnknownPayer,
    ReplacementDate,
    FutureTime,
    ClosedPeriod,
    EffectiveBurden,
    EffectiveAdjustment,
    ItemCancellationUnavailable,
    ItemMetadataCategoryUnavailable,
    ItemMetadataCancelled,
    CancellationUnavailable,
}

impl CorrectionBlock {
    pub fn code(self) -> &'static str {
        match self {
            Self::RecordedAdjustments => "recorded_adjustments",
            Self::LegacyAccounting => "legacy_accounting",
            Self::UnknownPayer => "unknown_payer",
            Self::ReplacementDate => "replacement_date",
            Self::FutureTime => "future_time",
            Self::ClosedPeriod => "closed_period",
            Self::EffectiveBurden => "effective_burden",
            Self::EffectiveAdjustment => "effective_adjustment",
            Self::ItemCancellationUnavailable => "item_cancellation_unavailable",
            Self::ItemMetadataCategoryUnavailable => "item_metadata_category_unavailable",
            Self::ItemMetadataCancelled => "item_metadata_cancelled",
            Self::CancellationUnavailable => "cancellation_unavailable",
        }
    }

    pub fn japanese(self) -> &'static str {
        match self {
            Self::RecordedAdjustments => {
                "調整履歴がある会計は置換できません。同じ日の時刻は訂正できます。会計全体の負担だけなら、合計を変えずに負担割合を訂正できます。"
            }
            Self::LegacyAccounting => {
                "旧形式で計上した会計は置換できません。帳簿の「会計の訂正」で利用できる変更を確認してください。"
            }
            Self::UnknownPayer => "支払元を確定してから訂正してください。",
            Self::FutureTime => "未来の時刻には訂正できません。過去の時刻を指定してください。",
            Self::ClosedPeriod => "締め済みの期間にある会計は訂正できません。",
            Self::CancellationUnavailable => "締め済みまたは統合後の会計は取り消せません。",
            Self::EffectiveBurden => {
                "負担割合を変更できません。会計の合計が0円でないこと、負担額が変わること、家計簿の現メンバーを指定していることを確認してください。"
            }
            Self::EffectiveAdjustment => {
                "調整を記録できません。変更額、支払い元、家計簿の現メンバー、調整を記録する期間を確認してください。"
            }
            Self::ItemCancellationUnavailable => {
                "品目を取り消せません。取消済みの品目、会計全体の調整がある会計、締め済みの期間は対象外です。"
            }
            Self::ItemMetadataCategoryUnavailable => {
                "会計全体の調整があるため、カテゴリは変更できません。品名は訂正できます。"
            }
            Self::ItemMetadataCancelled => "取消済みの品目は編集できません。",
            Self::ReplacementDate => {
                "この訂正では会計日を変更できません。調整履歴のある会計の時刻は同じ日付内で訂正してください。"
            }
        }
    }

    pub fn english(self) -> &'static str {
        match self {
            Self::RecordedAdjustments => {
                "This purchase has recorded adjustments. Use update_purchase with time_only for the time on its Tokyo date or effective_adjustment for a correction to its settled amount, payer, or burden without replacing items."
            }
            Self::LegacyAccounting => {
                "This purchase has legacy accounting records and cannot be replaced. Check the available changes in the purchase correction form in the ledger."
            }
            Self::UnknownPayer => "Choose a known payer before proposing a replacement.",
            Self::FutureTime => "Specify a transaction time in the past.",
            Self::ClosedPeriod => "Purchases in a closed period cannot be corrected.",
            Self::CancellationUnavailable => {
                "You cannot cancel a confirmed purchase in a closed period or one that contains merged purchases."
            }
            Self::EffectiveBurden => {
                "Check that the purchase has a non-zero total and that the active members and weights change the effective burden."
            }
            Self::EffectiveAdjustment => {
                "Check that the adjustment changes the effective total, payer or burden, uses active members, and is recorded in an open period."
            }
            Self::ItemCancellationUnavailable => {
                "This item cannot be cancelled if it is already cancelled, the purchase has a whole-purchase adjustment, or either accounting period is closed."
            }
            Self::ItemMetadataCategoryUnavailable => {
                "This purchase has a whole-purchase adjustment. Its categories cannot be changed, but item names can be corrected."
            }
            Self::ItemMetadataCancelled => "Cancelled items cannot be edited.",
            Self::ReplacementDate => {
                "This correction cannot change the Tokyo accounting date. To correct the time of an adjusted purchase, keep its existing Tokyo date. An eligible unadjusted purchase can change its date with time_only."
            }
        }
    }
}

pub(crate) fn replacement_block(
    previous: DateTime<Utc>,
    next: DateTime<Utc>,
    unknown_payer: bool,
    now: DateTime<Utc>,
) -> Option<CorrectionBlock> {
    if next > now
        || previous > now
        || next.with_timezone(&TOKYO_OFFSET).date_naive()
            != previous.with_timezone(&TOKYO_OFFSET).date_naive()
    {
        Some(CorrectionBlock::ReplacementDate)
    } else if unknown_payer {
        Some(CorrectionBlock::UnknownPayer)
    } else {
        None
    }
}

#[derive(QueryableByName)]
pub(crate) struct SupportedPurchase {
    #[diesel(sql_type = BigInt)]
    pub(crate) total_yen: i64,
    #[diesel(sql_type = BigInt)]
    adjustment_yen: i64,
    #[diesel(sql_type = Bool)]
    legacy_accounting: bool,
    #[diesel(sql_type = Bool)]
    recorded_adjustments: bool,
    #[diesel(sql_type = Bool)]
    known_payer: bool,
}

impl SupportedPurchase {
    pub(crate) fn block(&self) -> Option<CorrectionBlock> {
        self.block_for_selective(false)
    }

    pub(crate) fn block_for_proposed_patch(
        &self,
        proposed: &Value,
        patch: &crate::selective_purchase_correction::CorrectionPatch,
        occurred_at: DateTime<Utc>,
    ) -> Option<CorrectionBlock> {
        let preserves_adjustments = patch.preserves_recorded_adjustments(occurred_at);
        let web_time_only = proposed.get("webTimeOnly").and_then(Value::as_bool) == Some(true);
        let adjusted_mcp_time = self.recorded_adjustments && proposed.get("mcpTimePatch").is_some();
        if !preserves_adjustments && (web_time_only || adjusted_mcp_time) {
            Some(CorrectionBlock::ReplacementDate)
        } else {
            self.block_for_selective(preserves_adjustments)
        }
    }

    pub(crate) fn block_for_selective(
        &self,
        preserves_adjustments: bool,
    ) -> Option<CorrectionBlock> {
        if self.recorded_adjustments && !preserves_adjustments {
            Some(CorrectionBlock::RecordedAdjustments)
        } else if self.legacy_accounting {
            Some(CorrectionBlock::LegacyAccounting)
        } else if !self.known_payer {
            Some(CorrectionBlock::UnknownPayer)
        } else {
            None
        }
    }
}

pub(crate) async fn eligible(
    conn: &mut AsyncPgConnection,
    household: Uuid,
    purchase: Uuid,
) -> Result<SupportedPurchase, diesel::result::Error> {
    sql_query("
        SELECT COALESCE((SELECT sum(i.amount_yen)::bigint FROM purchase_items i
                         WHERE i.household_id = $1 AND i.purchase_id = $2), 0) AS total_yen,
               (EXISTS(SELECT 1 FROM journals WHERE household_id = $1 AND source_id = $2)
                OR EXISTS(SELECT 1 FROM purchase_corrections WHERE household_id = $1 AND purchase_id = $2)
                OR EXISTS(SELECT 1 FROM purchase_payments WHERE household_id = $1 AND purchase_id = $2)
                OR EXISTS(SELECT 1 FROM purchase_allocations WHERE household_id = $1 AND purchase_id = $2)
               ) AS legacy_accounting,
               count(*) > 0 AS recorded_adjustments,
               COALESCE(sum(amount_delta_yen)::bigint, 0) AS adjustment_yen,
               EXISTS(SELECT 1 FROM purchase_payers WHERE household_id = $1
                      AND purchase_id = $2 AND kind IN ('MEMBER', 'SHARED')) AS known_payer
        FROM recorded_purchase_adjustments
        WHERE household_id = $1 AND purchase_id = $2
    ")
    .bind::<SqlUuid, _>(household)
    .bind::<SqlUuid, _>(purchase)
    .get_result::<SupportedPurchase>(conn).await
}

pub(crate) fn selective_patch(
    proposed: &Value,
) -> Option<Result<crate::selective_purchase_correction::CorrectionPatch, serde_json::Error>> {
    if let Some(metadata) = proposed.get("itemMetadataPatch") {
        return Some(
            serde_json::from_value::<crate::selective_purchase_correction::ItemMetadataPatch>(
                metadata.clone(),
            )
            .map(Into::into),
        );
    }
    proposed
        .get("webPatch")
        .filter(|patch| !patch.is_null())
        .or_else(|| proposed.get("mcpTimePatch"))
        .or_else(|| proposed.get("mcpCancelPatch"))
        .map(|patch| serde_json::from_value(patch.clone()))
}

fn conflict(row: &Proposal, reason: &str) -> ProposalConflict {
    ProposalConflict {
        proposal_id: row.id,
        purchase_id: row.purchase_id,
        reason: reason.to_owned(),
    }
}

fn initial_preview() -> Preview {
    Preview {
        preview_id: None,
        expires_at: None,
        conflicts: Vec::new(),
        changes: Vec::new(),
        settlement_before: Vec::new(),
        settlement_after: Vec::new(),
        shared_before_yen: 0,
        shared_after_yen: 0,
        unknown_before_yen: 0,
        unknown_after_yen: 0,
    }
}

enum PreparedCorrection {
    Replacement(Box<EditPendingPurchase>),
    Fields(Box<crate::selective_purchase_correction::PatchPlan>),
    Adjustment(Box<RecordedAdjustment>),
}

fn map_patch_error(error: crate::selective_purchase_correction::TxError) -> TxError {
    match error {
        TransactionError::Workflow(crate::selective_purchase_correction::Error::Persistence) => {
            fail(Error::Persistence)
        }
        TransactionError::Workflow(_) => fail(Error::Conflict),
        TransactionError::Database(error) => TransactionError::Database(error),
        TransactionError::Pool(error) => TransactionError::Pool(error),
    }
}

fn map_adjustment_error(error: crate::recorded_purchase_adjustment::TxError) -> TxError {
    match error {
        TransactionError::Workflow(WorkflowFailure::Infrastructure(_)) => fail(Error::Persistence),
        TransactionError::Workflow(_) => fail(Error::Conflict),
        TransactionError::Database(error) => TransactionError::Database(error),
        TransactionError::Pool(error) => TransactionError::Pool(error),
    }
}

async fn evaluate(
    conn: &mut AsyncPgConnection,
    actor: Actor,
    ids: &[Uuid],
    preview_id: Uuid,
    build: BuildReplacement,
) -> Result<Preview, TxError> {
    let mut summary = initial_preview();
    let rows = sql_query(format!(
        "{SELECT_PROPOSALS} AND q.id = ANY($2) ORDER BY q.purchase_id, q.id FOR UPDATE OF p, q"
    ))
    .bind::<SqlUuid, _>(actor.household_id)
    .bind::<Array<SqlUuid>, _>(ids)
    .load::<Proposal>(conn)
    .await?;
    if rows.len() != ids.len() {
        return Err(fail(Error::Forbidden));
    }
    let mut seen = BTreeSet::new();
    let duplicate_targets = rows
        .iter()
        .filter(|row| proposal_status(row) == "pending")
        .filter_map(|row| (!seen.insert(row.purchase_id)).then_some(row.purchase_id))
        .collect::<BTreeSet<_>>();
    let mut commands = Vec::new();
    let as_of = Utc::now();
    let names = names(conn, actor.household_id).await?;
    for row in rows {
        if row.proposed.get("webPatch").is_some() && row.proposed_by != actor.member_id {
            return Err(fail(Error::Forbidden));
        }
        let unavailable = match proposal_status(&row) {
            "applied" => Some("already_applied"),
            "superseded" => Some("superseded"),
            "withdrawn" => Some("withdrawn"),
            "stale" => Some("stale"),
            _ => None,
        };
        if let Some(reason) = unavailable {
            summary.conflicts.push(conflict(&row, reason));
            continue;
        }
        if duplicate_targets.contains(&row.purchase_id) {
            summary.conflicts.push(conflict(&row, "multiple_proposals"));
            continue;
        }
        let eligibility = eligible(conn, actor.household_id, row.purchase_id).await?;
        if let Some(patch) = adjustment_patch(&row.proposed) {
            if let Some(reason) = eligibility.block_for_selective(true) {
                summary.conflicts.push(conflict(&row, reason.code()));
                continue;
            }
            let Ok(patch) = patch else {
                summary.conflicts.push(conflict(&row, "invalid_proposal"));
                continue;
            };
            let failure = match &patch {
                ProposedAdjustment::Burden(_) => CorrectionBlock::EffectiveBurden,
                ProposedAdjustment::Effective(_) => CorrectionBlock::EffectiveAdjustment,
                ProposedAdjustment::ItemCancellation(_) => {
                    CorrectionBlock::ItemCancellationUnavailable
                }
            };
            let planned = match plan_proposed_adjustment(
                conn,
                actor.household_id,
                row.purchase_id,
                row.occurred_at,
                as_of,
                patch,
            )
            .await
            {
                Ok(plan) => plan,
                Err(error) => match map_adjustment_error(error) {
                    TransactionError::Workflow(Exit::Failure(Error::Conflict)) => {
                        summary.conflicts.push(conflict(&row, failure.code()));
                        continue;
                    }
                    error => return Err(error),
                },
            };
            let (before_yen, after_yen) = planned.totals();
            summary.changes.push(Change {
                proposal_ids: vec![row.id],
                purchase_id: row.purchase_id,
                merchant: row.merchant.clone(),
                before_yen,
                after_yen,
                before_occurred_at: row.occurred_at,
                after_occurred_at: row.occurred_at,
                previous: row.previous.clone(),
                proposed: planned.display(&row.proposed, &names),
            });
            commands.push((row, PreparedCorrection::Adjustment(Box::new(planned))));
            continue;
        }
        if let Some(patch) = selective_patch(&row.proposed) {
            let Ok(patch) = patch else {
                summary.conflicts.push(conflict(&row, "invalid_proposal"));
                continue;
            };
            if let Some(reason) =
                eligibility.block_for_proposed_patch(&row.proposed, &patch, row.occurred_at)
            {
                summary.conflicts.push(conflict(&row, reason.code()));
                continue;
            }
            let planned = match crate::selective_purchase_correction::plan(
                conn,
                actor.household_id,
                row.purchase_id,
                row.base_revision,
                &patch,
                as_of,
            )
            .await
            {
                Ok(plan) => plan,
                Err(TransactionError::Workflow(
                    crate::selective_purchase_correction::Error::CancellationUnavailable,
                )) => {
                    summary.conflicts.push(conflict(
                        &row,
                        CorrectionBlock::CancellationUnavailable.code(),
                    ));
                    continue;
                }
                Err(TransactionError::Workflow(
                    crate::selective_purchase_correction::Error::Blocked(reason),
                )) => {
                    summary.conflicts.push(conflict(&row, reason.code()));
                    continue;
                }
                Err(error) => match map_patch_error(error) {
                    TransactionError::Workflow(Exit::Failure(Error::Conflict)) => {
                        summary.conflicts.push(conflict(&row, "invalid_proposal"));
                        continue;
                    }
                    error => return Err(error),
                },
            };
            summary.changes.push(Change {
                proposal_ids: vec![row.id],
                purchase_id: row.purchase_id,
                merchant: row.merchant.clone(),
                before_yen: eligibility
                    .total_yen
                    .checked_add(eligibility.adjustment_yen)
                    .ok_or_else(|| fail(Error::Persistence))?,
                after_yen: planned
                    .total
                    .checked_add(eligibility.adjustment_yen)
                    .ok_or_else(|| fail(Error::Persistence))?,
                before_occurred_at: row.occurred_at,
                after_occurred_at: planned.occurred_at,
                previous: row.previous.clone(),
                proposed: planned.display.clone(),
            });
            commands.push((row, PreparedCorrection::Fields(Box::new(planned))));
            continue;
        }
        if let Some(reason) = eligibility.block() {
            summary.conflicts.push(conflict(&row, reason.code()));
            continue;
        }
        let Some(command) = build(
            actor,
            row.purchase_id,
            row.base_revision,
            row.id,
            row.proposed.clone(),
        ) else {
            summary.conflicts.push(conflict(&row, "invalid_proposal"));
            continue;
        };
        let occurred_at = command.submitted.purchase.occurred_at.value();
        if let Some(reason) = replacement_block(
            row.occurred_at,
            occurred_at,
            command.submitted.details.payer
                == Some(bookkeeping_domain::purchase_payer::PurchasePayer::Unknown),
            as_of,
        ) {
            summary.conflicts.push(conflict(&row, reason.code()));
            continue;
        }
        let after_yen = command
            .submitted
            .details
            .item_allocations
            .iter()
            .map(|allocation| allocation.amount.value())
            .try_fold(0_i64, i64::checked_add)
            .ok_or_else(|| fail(Error::InvalidInput))?;
        summary.changes.push(Change {
            proposal_ids: vec![row.id],
            purchase_id: row.purchase_id,
            merchant: row.merchant.clone(),
            before_yen: eligibility.total_yen,
            after_yen,
            before_occurred_at: row.occurred_at,
            after_occurred_at: occurred_at,
            previous: row.previous.clone(),
            proposed: row.proposed.clone(),
        });
        commands.push((row, PreparedCorrection::Replacement(Box::new(command))));
    }
    if !summary.conflicts.is_empty() {
        return Ok(summary);
    }
    let before = settlement(conn, actor, as_of).await?;
    for (row, command) in commands {
        let updated = conn.transaction::<(), TxError, _>(async |conn| {
            let prior = sql_query("
                SELECT jsonb_build_object(
                    'purchase', to_jsonb(p),
                    'items', COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.id) FROM purchase_items i
                                       WHERE i.household_id = p.household_id AND i.purchase_id = p.id), '[]'),
                    'payer', (SELECT to_jsonb(pay) FROM purchase_payers pay
                              WHERE pay.household_id = p.household_id AND pay.purchase_id = p.id),
                    'weights', COALESCE((SELECT jsonb_agg(to_jsonb(w) ORDER BY w.member_id) FROM purchase_member_allocation_weights w
                                       WHERE w.household_id = p.household_id AND w.purchase_id = p.id), '[]'),
                    'shares', COALESCE((SELECT jsonb_agg(to_jsonb(s) ORDER BY s.item_id, s.member_id) FROM purchase_item_member_allocations s
                                       WHERE s.household_id = p.household_id AND s.purchase_id = p.id), '[]')
                ) AS prior
                FROM purchases p
                WHERE p.household_id = $1 AND p.id = $2")
                .bind::<SqlUuid, _>(actor.household_id)
                .bind::<SqlUuid, _>(row.purchase_id)
                .get_result::<StateSnapshot>(conn).await?.prior;
            match command {
                PreparedCorrection::Replacement(command) => {
                    crate::simple_purchase::replace_purchase_in_transaction(conn, *command, true)
                        .await
                        .map_err(|error| match error {
                            TransactionError::Workflow(_) => fail(Error::Conflict),
                            TransactionError::Database(error) => TransactionError::Database(error),
                            TransactionError::Pool(error) => TransactionError::Pool(error),
                        })?;
                }
                PreparedCorrection::Adjustment(planned) => {
                    apply_recorded_adjustment(
                        conn,
                        AdjustmentApproval {
                            household: actor.household_id,
                            purchase: row.purchase_id,
                            actor: actor.member_id,
                            proposal: row.id,
                            revision: row.base_revision,
                            now: as_of,
                            reason: &row.reason,
                        },
                        *planned,
                    )
                    .await
                    .map_err(map_adjustment_error)?;
                }
                PreparedCorrection::Fields(planned) => {
                    crate::selective_purchase_correction::apply(conn,*planned,actor.member_id,as_of)
                        .await.map_err(map_patch_error)?;
                }
            }
            sql_query("UPDATE mcp_purchase_correction_proposals SET approval = $3 WHERE household_id = $1 AND id = $2")
                .bind::<SqlUuid, _>(actor.household_id)
                .bind::<SqlUuid, _>(row.id)
                .bind::<Jsonb, _>(json!({"member_id":actor.member_id, "preview_id":preview_id, "applied_at":as_of, "prior":prior}))
                .execute(conn).await?;
            Ok(())
        }).await;
        match updated {
            Ok(()) => (),
            Err(TransactionError::Workflow(Exit::Failure(Error::Conflict))) => {
                summary.conflicts.push(conflict(&row, "invalid_proposal"));
            }
            Err(error) => return Err(error),
        }
    }
    if !summary.conflicts.is_empty() {
        return Ok(summary);
    }
    let after = settlement(conn, actor, as_of).await?;
    summary.settlement_before = settlement_view(&before, &names);
    summary.settlement_after = settlement_view(&after, &names);
    summary.shared_before_yen = before.shared_carry_yen;
    summary.shared_after_yen = after.shared_carry_yen;
    summary.unknown_before_yen = before.unknown_payer_yen;
    summary.unknown_after_yen = after.unknown_payer_yen;
    Ok(summary)
}

async fn settlement(
    conn: &mut AsyncPgConnection,
    actor: Actor,
    as_of: DateTime<Utc>,
) -> Result<ActualSettlement, TxError> {
    super::settlement_query::live_outstanding(conn, actor.household_id, as_of)
        .await
        .map_err(|_| fail(Error::Persistence))
}

#[derive(QueryableByName)]
struct MemberName {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Text)]
    display_name: String,
}

pub(crate) async fn names(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
) -> Result<BTreeMap<String, String>, diesel::result::Error> {
    Ok(sql_query(
        "SELECT m.id, COALESCE(hm.display_name_override, m.display_name) AS display_name
                  FROM household_members hm JOIN members m ON m.id = hm.member_id
                  WHERE hm.household_id = $1",
    )
    .bind::<SqlUuid, _>(household_id)
    .load::<MemberName>(conn)
    .await?
    .into_iter()
    .map(|row| (row.id.to_string(), row.display_name))
    .collect())
}

pub(crate) fn settlement_view(
    snapshot: &ActualSettlement,
    names: &BTreeMap<String, String>,
) -> Vec<SettlementMember> {
    snapshot
        .members
        .iter()
        .map(|(id, row)| SettlementMember {
            member_id: id.clone(),
            display_name: names
                .get(id)
                .cloned()
                .unwrap_or_else(|| "メンバー".to_owned()),
            amount_yen: row.net_yen,
            burden_yen: row.cost_share_yen,
            personal_payments_yen: row.personal_payments_yen,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposal_selection_requires_unique_nonempty_ids() {
        let id = Uuid::from_u128(1);
        assert!(matches!(sorted_ids(vec![]), Err(Error::InvalidInput)));
        assert!(matches!(
            sorted_ids(vec![Uuid::nil()]),
            Err(Error::InvalidInput)
        ));
        assert!(matches!(sorted_ids(vec![id, id]), Err(Error::InvalidInput)));
        assert_eq!(sorted_ids(vec![Uuid::from_u128(2), id]).unwrap()[0], id);
    }
}
