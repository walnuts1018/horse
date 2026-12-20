use std::collections::{BTreeMap, BTreeSet};

use bookkeeping_application::{
    actual_settlement::ActualSettlement,
    purchase_mutations::{ReviewPurchaseCommand, ReviewPurchaseDecision, ReviewPurchaseRejection},
    workflow_failure::WorkflowFailure,
};
use bookkeeping_postgres::{
    pending_settlement::{PendingFilters, PendingTotals, pending_rows, pending_totals},
    settlement_query::live_outstanding,
};
use chrono::{DateTime, Utc};
use diesel::{
    ExpressionMethods, OptionalExtension, QueryDsl, QueryableByName, sql_query,
    sql_types::{BigInt, Jsonb, Nullable, Text, Timestamptz, Uuid as SqlUuid},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_authorization::{Operation, authorize};
use horse_postgres_common::{
    AsyncPgConnection, PgPool, TransactionError, with_serializable_transaction,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::schema::public::{purchase_items, purchases};

pub const MAX_REVIEW_PURCHASES: usize = 500;
pub const MAX_REVIEW_SUMMARY_BYTES: usize = 24_000;
pub const INLINE_REVIEW_PURCHASES: usize = 25;
pub const MAX_REVIEW_ITEMS: i64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpPurchaseReviewAction {
    Confirm,
    Reject,
    Delete,
    Reopen,
}

impl McpPurchaseReviewAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Reject => "reject",
            Self::Delete => "delete",
            Self::Reopen => "reopen",
        }
    }

    fn action_text(self) -> &'static str {
        match self {
            Self::Confirm => "確定",
            Self::Reject => "却下",
            Self::Delete => "削除（取り消し可能）",
            Self::Reopen => "未確認に戻す",
        }
    }

    fn accepts_current_state(self, status: &str, review: &str) -> bool {
        match self {
            Self::Reopen => matches!(review, "confirmed" | "rejected" | "deleted"),
            _ => review == "pending" && status == "DRAFT",
        }
    }

    fn decision(self) -> ReviewPurchaseDecision {
        match self {
            Self::Confirm => ReviewPurchaseDecision::Confirm {
                confirm_unknown_payment: false,
            },
            Self::Reject => ReviewPurchaseDecision::Reject,
            Self::Delete => ReviewPurchaseDecision::Delete,
            Self::Reopen => ReviewPurchaseDecision::Reopen,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ReviewActor {
    pub household_id: Uuid,
    pub member_id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewTarget {
    pub purchase_id: Uuid,
    pub revision: i64,
}

#[derive(Debug)]
pub struct PreviewRequest {
    pub actor: ReviewActor,
    pub action: McpPurchaseReviewAction,
    pub purchases: Vec<ReviewTarget>,
    pub agent_display_name: Option<String>,
}

#[derive(Debug)]
pub struct ExecuteRequest {
    pub actor: ReviewActor,
    pub action: McpPurchaseReviewAction,
    pub preview_id: Uuid,
    pub selection_fingerprint: Option<String>,
    pub purchases: Vec<ReviewTarget>,
    pub total_yen: i64,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ReviewRow {
    #[serde(flatten)]
    target: ReviewTarget,
    merchant: String,
    occurred_at: DateTime<Utc>,
    amount_yen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MemberImpact {
    member_id: String,
    member_name: String,
    before_yen: i64,
    after_yen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ReviewImpact {
    members: Vec<MemberImpact>,
    shared_before_yen: i64,
    shared_after_yen: i64,
    unknown_before_yen: i64,
    unknown_after_yen: i64,
    #[serde(default)]
    pending: Option<PendingImpact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PendingImpact {
    members: Vec<MemberImpact>,
    before: PendingImpactTotals,
    after: PendingImpactTotals,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PendingImpactTotals {
    count: usize,
    total_yen: i64,
    shared_expenses_yen: i64,
    unknown_payer_yen: i64,
    missing_burden_count: usize,
}

struct SettlementSnapshot {
    confirmed: ActualSettlement,
    pending: PendingTotals,
    pending_count: usize,
}

impl SettlementSnapshot {
    fn pending_totals(&self) -> PendingImpactTotals {
        PendingImpactTotals {
            count: self.pending_count,
            total_yen: self.pending.total_yen,
            shared_expenses_yen: self.pending.known.shared_expenses_yen,
            unknown_payer_yen: self.pending.unknown,
            missing_burden_count: self.pending.missing,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPreview {
    pub preview_id: Uuid,
    pub expires_at: DateTime<Utc>,
    household_name: String,
    action: McpPurchaseReviewAction,
    agent_display_name: Option<String>,
    purchases: Vec<ReviewRow>,
    count: usize,
    total_yen: i64,
    impact: ReviewImpact,
    summary: String,
}

impl ReviewPreview {
    pub fn execution_arguments(&self, household_id: Uuid) -> serde_json::Value {
        let mut arguments = serde_json::json!({
            "household_id": household_id,
            "preview_id": self.preview_id,
            "total_yen": self.total_yen,
            "summary": self.summary,
        });
        if self.uses_compact_selection() {
            arguments["selection_fingerprint"] = self.selection_fingerprint().into();
        } else {
            arguments["purchases"] = serde_json::json!(
                self.purchases
                    .iter()
                    .map(|row| row.target)
                    .collect::<Vec<_>>()
            );
        }
        arguments
    }

    pub fn tool_view(&self) -> serde_json::Value {
        let mut view = serde_json::json!(self);
        if self.uses_compact_selection()
            && let Some(fields) = view.as_object_mut()
        {
            fields.remove("purchases");
            fields.insert(
                "selection_fingerprint".into(),
                self.selection_fingerprint().into(),
            );
        }
        view
    }

    fn uses_compact_selection(&self) -> bool {
        self.purchases.len() > INLINE_REVIEW_PURCHASES
    }

    fn selection_fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        for row in &self.purchases {
            hasher.update(row.target.purchase_id.as_bytes());
            hasher.update(row.target.revision.to_be_bytes());
        }
        hex::encode(hasher.finalize())
    }
}

#[derive(Debug)]
pub enum McpReviewError {
    PermissionRequired,
    InvalidInput,
    ConflictingPreview,
    TooManyPreviews,
    RequiresSmallerBatch,
    ReviewRejected(ReviewPurchaseRejection),
    Persistence,
}

#[derive(Debug)]
enum Exit {
    Rejected(McpReviewError),
    Preview(Box<ReviewImpact>),
}

type TxError = TransactionError<Exit>;

fn rejected(error: McpReviewError) -> TxError {
    TransactionError::Workflow(Exit::Rejected(error))
}

fn map_error(error: TxError) -> McpReviewError {
    match error {
        TransactionError::Workflow(Exit::Rejected(error)) => error,
        TransactionError::Database(error)
            if horse_postgres_common::is_retryable_serialization_or_deadlock(&error) =>
        {
            McpReviewError::ConflictingPreview
        }
        _ => McpReviewError::Persistence,
    }
}

fn canonical_targets(mut targets: Vec<ReviewTarget>) -> Result<Vec<ReviewTarget>, McpReviewError> {
    if !(1..=MAX_REVIEW_PURCHASES).contains(&targets.len())
        || targets
            .iter()
            .any(|row| row.purchase_id.is_nil() || row.revision < 1)
    {
        return Err(McpReviewError::InvalidInput);
    }
    targets.sort_unstable_by_key(|row| row.purchase_id);
    if targets
        .windows(2)
        .any(|pair| pair[0].purchase_id == pair[1].purchase_id)
    {
        return Err(McpReviewError::InvalidInput);
    }
    Ok(targets)
}

fn agent_name(name: Option<String>) -> Result<Option<String>, McpReviewError> {
    let Some(name) = name else { return Ok(None) };
    if name.is_empty()
        || name.trim() != name
        || name.len() > 240
        || name.chars().any(char::is_control)
    {
        return Err(McpReviewError::InvalidInput);
    }
    Ok(Some(name))
}

#[derive(QueryableByName)]
struct ActiveCount {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[derive(QueryableByName)]
struct Expiry {
    #[diesel(sql_type = Timestamptz)]
    expires_at: DateTime<Utc>,
}

#[derive(QueryableByName)]
struct StoredPreview {
    #[diesel(sql_type = Jsonb)]
    payload: serde_json::Value,
}

pub async fn preview(
    pool: &PgPool,
    request: PreviewRequest,
) -> Result<ReviewPreview, McpReviewError> {
    let targets = canonical_targets(request.purchases)?;
    if targets.len() > INLINE_REVIEW_PURCHASES && request.action != McpPurchaseReviewAction::Confirm
    {
        return Err(McpReviewError::RequiresSmallerBatch);
    }
    let agent_display_name = agent_name(request.agent_display_name)?;
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            let actor = request.actor;
            let joined_at = authorize_review(conn, actor).await?;
            sql_query(
                "DELETE FROM mcp_purchase_review_previews
             WHERE household_id = $1 AND member_id = $2
               AND (expires_at <= clock_timestamp() OR membership_joined_at <> $3)",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<Timestamptz, _>(joined_at)
            .execute(conn)
            .await?;
            let active = sql_query(
                "SELECT count(*) AS count FROM mcp_purchase_review_previews
             WHERE household_id = $1 AND member_id = $2",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .get_result::<ActiveCount>(conn)
            .await?
            .count;
            if active >= 25 {
                return Err(rejected(McpReviewError::TooManyPreviews));
            }
            let preview_id = Uuid::new_v4();
            let (household_name, purchases) =
                load_review_rows(conn, actor.household_id, request.action, &targets).await?;
            let total_yen = total(&purchases)?;
            let impact = match conn
                .transaction::<(), TxError, _>(async |conn| {
                    let impact =
                        apply_and_measure(conn, actor, request.action, preview_id, &targets)
                            .await?;
                    // 本番と同じレビューで精算差を算出するため、見積り中の変更はセーブポイントで取り消す。
                    Err(TransactionError::Workflow(Exit::Preview(Box::new(impact))))
                })
                .await
            {
                Err(TransactionError::Workflow(Exit::Preview(impact))) => *impact,
                Err(error) => return Err(error),
                Ok(()) => return Err(rejected(McpReviewError::Persistence)),
            };
            let expires_at =
                sql_query("SELECT clock_timestamp() + interval '5 minutes' AS expires_at")
                    .get_result::<Expiry>(conn)
                    .await?
                    .expires_at;
            let mut preview = ReviewPreview {
                preview_id,
                expires_at,
                household_name,
                action: request.action,
                agent_display_name,
                count: targets.len(),
                purchases,
                total_yen,
                impact,
                summary: String::new(),
            };
            preview.summary = render_summary(&preview);
            if preview.summary.len() > MAX_REVIEW_SUMMARY_BYTES {
                return Err(rejected(McpReviewError::InvalidInput));
            }
            sql_query(
                "INSERT INTO mcp_purchase_review_previews
               (id, household_id, member_id, membership_joined_at, action, expires_at, payload)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind::<SqlUuid, _>(preview_id)
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<Timestamptz, _>(joined_at)
            .bind::<Text, _>(request.action.as_str())
            .bind::<Timestamptz, _>(expires_at)
            .bind::<Jsonb, _>(encode_json(&preview)?)
            .execute(conn)
            .await?;
            Ok(preview)
        })
    })
    .await
    .map_err(map_error)
}

pub async fn execute(
    pool: &PgPool,
    request: ExecuteRequest,
) -> Result<ReviewPreview, McpReviewError> {
    let explicit_targets = match (request.purchases.is_empty(), &request.selection_fingerprint) {
        (true, Some(fingerprint)) if fingerprint.len() == 64 => None,
        (false, None) => Some(canonical_targets(request.purchases)?),
        _ => return Err(McpReviewError::InvalidInput),
    };
    if request.preview_id.is_nil() || request.summary.len() > MAX_REVIEW_SUMMARY_BYTES {
        return Err(McpReviewError::InvalidInput);
    }
    with_serializable_transaction(pool, move |conn| Box::pin(async move {
        let actor = request.actor;
        let joined_at = authorize_review(conn, actor).await?;
        let stored = sql_query(
            "SELECT payload FROM mcp_purchase_review_previews
             WHERE id = $1 AND household_id = $2 AND member_id = $3 AND membership_joined_at = $4
               AND action = $5 AND expires_at > clock_timestamp()
             FOR UPDATE",
        )
        .bind::<SqlUuid, _>(request.preview_id)
        .bind::<SqlUuid, _>(actor.household_id)
        .bind::<SqlUuid, _>(actor.member_id)
        .bind::<Timestamptz, _>(joined_at)
        .bind::<Text, _>(request.action.as_str())
        .get_result::<StoredPreview>(conn).await.optional()?
        .ok_or_else(|| rejected(McpReviewError::ConflictingPreview))?;
        let preview: ReviewPreview = serde_json::from_value(stored.payload)
            .map_err(|_| rejected(McpReviewError::Persistence))?;
        let targets = if let Some(targets) = explicit_targets {
            targets
        } else {
            if !preview.uses_compact_selection()
                || request.selection_fingerprint.as_deref() != Some(&preview.selection_fingerprint())
            {
                return Err(rejected(McpReviewError::ConflictingPreview));
            }
            canonical_targets(preview.purchases.iter().map(|row| row.target).collect())
                .map_err(rejected)?
        };
        let (household_name, rows) = load_review_rows(
            conn, request.actor.household_id, request.action, &targets,
        ).await?;
        if preview.purchases != rows || preview.total_yen != request.total_yen || preview.total_yen != total(&rows)?
            || preview.summary != request.summary || preview.summary != render_summary(&preview)
            || preview.household_name != household_name || preview.expires_at <= Utc::now()
        {
            return Err(rejected(McpReviewError::ConflictingPreview));
        }
        let impact = apply_and_measure(
            conn, request.actor, request.action, request.preview_id, &targets,
        ).await?;
        if impact != preview.impact {
            return Err(rejected(McpReviewError::ConflictingPreview));
        }
        let consumed = sql_query(
            "DELETE FROM mcp_purchase_review_previews WHERE id = $1 AND expires_at > clock_timestamp()",
        )
        .bind::<SqlUuid, _>(request.preview_id).execute(conn).await?;
        if consumed != 1 {
            return Err(rejected(McpReviewError::ConflictingPreview));
        }
        sql_query(
            "INSERT INTO mcp_purchase_review_actions
               (id, household_id, actor_id, action, agent_display_name, purchase_rows)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind::<SqlUuid, _>(request.preview_id)
        .bind::<SqlUuid, _>(request.actor.household_id)
        .bind::<SqlUuid, _>(request.actor.member_id)
        .bind::<Text, _>(request.action.as_str())
        .bind::<Nullable<Text>, _>(preview.agent_display_name.as_deref())
        .bind::<Jsonb, _>(encode_json(&preview.purchases)?)
        .execute(conn).await?;
        Ok(preview)
    })).await.map_err(map_error)
}

async fn authorize_review(
    conn: &mut AsyncPgConnection,
    actor: ReviewActor,
) -> Result<DateTime<Utc>, TxError> {
    let (role, joined_at) = household_postgres::household_access::active_membership_for_share(
        conn,
        actor.household_id,
        actor.member_id,
    )
    .await?
    .ok_or_else(|| rejected(McpReviewError::PermissionRequired))?;
    authorize(Some(&role), Operation::FinancialData)
        .map_err(|_| rejected(McpReviewError::PermissionRequired))?;
    Ok(joined_at)
}

#[derive(QueryableByName, Serialize)]
pub struct ReopenablePurchase {
    #[diesel(sql_type = SqlUuid)]
    pub purchase_id: Uuid,
    #[diesel(sql_type = BigInt)]
    pub revision: i64,
    #[diesel(sql_type = Text)]
    pub merchant: String,
    #[diesel(sql_type = Timestamptz)]
    pub occurred_at: DateTime<Utc>,
    #[diesel(sql_type = Text)]
    pub review_status: String,
    #[diesel(sql_type = BigInt)]
    pub amount_yen: i64,
}

#[derive(Serialize)]
pub struct ReopenablePage {
    pub purchases: Vec<ReopenablePurchase>,
    pub next_cursor: Option<Uuid>,
}

pub async fn list_reopenable(
    pool: &PgPool,
    actor: ReviewActor,
    after: Option<Uuid>,
    limit: u8,
) -> Result<ReopenablePage, McpReviewError> {
    let limit = usize::from(limit);
    if !(1..=INLINE_REVIEW_PURCHASES).contains(&limit) {
        return Err(McpReviewError::InvalidInput);
    }
    with_serializable_transaction(pool, move |conn| {
        Box::pin(async move {
            authorize_review(conn, actor).await?;
            let mut rows = sql_query(
                "WITH page AS (
                    SELECT p.id, p.revision, p.merchant, p.occurred_at, p.review_status
                    FROM purchases p
                    WHERE p.household_id = $1 AND ($3 IS NULL OR p.id < $3)
                      AND p.review_status IN ('confirmed', 'rejected', 'deleted')
                      AND purchase_review_can_reopen(
                          $1, p.id, p.revision, $2, p.review_status
                      )
                      AND NOT EXISTS (
                          SELECT 1 FROM accounting_periods a
                          WHERE a.household_id = $1 AND a.status = 'CLOSED'
                            AND a.period_start >= date_trunc(
                                'month', p.occurred_at AT TIME ZONE 'Asia/Tokyo'
                            )::date
                      )
                    ORDER BY p.id DESC LIMIT $4
                 )
                 SELECT p.id AS purchase_id, p.revision, p.merchant, p.occurred_at,
                        p.review_status, COALESCE(items.amount_yen, 0)::bigint AS amount_yen
                 FROM page p
                 LEFT JOIN LATERAL (
                     SELECT sum(amount_yen) AS amount_yen
                     FROM purchase_items WHERE household_id = $1 AND purchase_id = p.id
                 ) items ON true
                 ORDER BY p.id DESC",
            )
            .bind::<SqlUuid, _>(actor.household_id)
            .bind::<SqlUuid, _>(actor.member_id)
            .bind::<Nullable<SqlUuid>, _>(after)
            .bind::<BigInt, _>((limit + 1) as i64)
            .load::<ReopenablePurchase>(conn)
            .await?;
            let has_more = rows.len() > limit;
            rows.truncate(limit);
            let next_cursor = rows.last().filter(|_| has_more).map(|row| row.purchase_id);
            Ok(ReopenablePage {
                purchases: rows,
                next_cursor,
            })
        })
    })
    .await
    .map_err(map_error)
}

#[derive(QueryableByName)]
struct DisplayName {
    #[diesel(sql_type = Text)]
    name: String,
}

async fn load_review_rows(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    action: McpPurchaseReviewAction,
    targets: &[ReviewTarget],
) -> Result<(String, Vec<ReviewRow>), TxError> {
    let household_name = sql_query("SELECT name FROM households WHERE id = $1")
        .bind::<SqlUuid, _>(household_id)
        .get_result::<DisplayName>(conn)
        .await?
        .name;
    let ids = targets
        .iter()
        .map(|row| row.purchase_id)
        .collect::<Vec<_>>();
    let rows = purchases::table
        .filter(purchases::household_id.eq(household_id))
        .filter(purchases::id.eq_any(&ids))
        .select((
            purchases::id,
            purchases::revision,
            purchases::merchant,
            purchases::occurred_at,
            purchases::status,
            purchases::review_status,
        ))
        .order(purchases::id)
        .load::<(Uuid, i64, String, DateTime<Utc>, String, String)>(conn)
        .await?;
    if rows.len() != targets.len() {
        return Err(rejected(McpReviewError::ConflictingPreview));
    }
    let items = purchase_items::table
        .filter(purchase_items::household_id.eq(household_id))
        .filter(purchase_items::purchase_id.eq_any(&ids))
        .select((purchase_items::purchase_id, purchase_items::amount_yen))
        .limit(MAX_REVIEW_ITEMS + 1)
        .load::<(Uuid, i64)>(conn)
        .await?;
    if items.len() > MAX_REVIEW_ITEMS as usize {
        return Err(rejected(McpReviewError::InvalidInput));
    }
    let mut totals = BTreeMap::<Uuid, i64>::new();
    for (id, amount) in items {
        let sum = totals.entry(id).or_default();
        *sum = sum
            .checked_add(amount)
            .ok_or_else(|| rejected(McpReviewError::InvalidInput))?;
    }
    let purchases = rows
        .into_iter()
        .zip(targets)
        .map(
            |((id, revision, merchant, occurred_at, status, review), target)| {
                if (id, revision) != (target.purchase_id, target.revision)
                    || !action.accepts_current_state(&status, &review)
                {
                    return Err(rejected(McpReviewError::ConflictingPreview));
                }
                Ok(ReviewRow {
                    target: *target,
                    merchant,
                    occurred_at,
                    amount_yen: totals.get(&id).copied().unwrap_or_default(),
                })
            },
        )
        .collect::<Result<Vec<_>, _>>()?;
    Ok((household_name, purchases))
}

fn total(rows: &[ReviewRow]) -> Result<i64, TxError> {
    rows.iter()
        .map(|row| row.amount_yen)
        .try_fold(0_i64, i64::checked_add)
        .ok_or_else(|| rejected(McpReviewError::InvalidInput))
}

async fn apply_and_measure(
    conn: &mut AsyncPgConnection,
    actor: ReviewActor,
    action: McpPurchaseReviewAction,
    preview_id: Uuid,
    targets: &[ReviewTarget],
) -> Result<ReviewImpact, TxError> {
    let as_of = Utc::now();
    let before = settlement_snapshot(conn, actor.household_id, as_of).await?;
    let commands = targets
        .iter()
        .map(|target| {
            Ok(ReviewPurchaseCommand {
                actor_id: actor.member_id,
                purchase_id: target.purchase_id,
                expected_revision: target.revision,
                decision: action.decision(),
                payer: None,
                idempotency_key: format!("mcp-review/{preview_id}/{}", target.purchase_id),
                request_fingerprint: Sha256::digest(
                    serde_json::to_vec(&(
                        actor.household_id,
                        actor.member_id,
                        action,
                        preview_id,
                        target,
                    ))
                    .map_err(|_| rejected(McpReviewError::Persistence))?,
                )
                .into(),
            })
        })
        .collect::<Result<Vec<_>, TxError>>()?;
    if targets.len() > INLINE_REVIEW_PURCHASES {
        if action != McpPurchaseReviewAction::Confirm
            || !crate::purchase_review::confirm_member_drafts_in_batch(
                conn,
                actor.household_id,
                actor.member_id,
                &commands,
            )
            .await
            .map_err(map_purchase_review_error)?
        {
            return Err(rejected(McpReviewError::RequiresSmallerBatch));
        }
    } else {
        for command in commands {
            crate::purchase_review::review_in_transaction(conn, command)
                .await
                .map_err(map_purchase_review_error)?;
        }
    }
    let after = settlement_snapshot(conn, actor.household_id, as_of).await?;
    impact(conn, actor.household_id, &before, &after).await
}

async fn settlement_snapshot(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    as_of: DateTime<Utc>,
) -> Result<SettlementSnapshot, TxError> {
    let confirmed = live_outstanding(conn, household_id, as_of)
        .await
        .map_err(|_| rejected(McpReviewError::Persistence))?;
    // 日付が未来の買い物も確認一覧から処理できるため、未確認分は取引日で切り捨てない。
    let rows = pending_rows(conn, household_id, &PendingFilters::default(), None).await?;
    let pending = pending_totals(&rows).map_err(|_| rejected(McpReviewError::Persistence))?;
    Ok(SettlementSnapshot {
        confirmed,
        pending,
        pending_count: rows.len(),
    })
}

fn map_purchase_review_error(
    error: TransactionError<WorkflowFailure<ReviewPurchaseRejection, String>>,
) -> TxError {
    match error {
        TransactionError::Workflow(WorkflowFailure::Decision(cause)) => {
            rejected(McpReviewError::ReviewRejected(cause))
        }
        TransactionError::Workflow(WorkflowFailure::NotFound | WorkflowFailure::Conflict) => {
            rejected(McpReviewError::ConflictingPreview)
        }
        TransactionError::Workflow(WorkflowFailure::Infrastructure(_)) => {
            rejected(McpReviewError::Persistence)
        }
        TransactionError::Database(error) => TransactionError::Database(error),
        TransactionError::Pool(error) => TransactionError::Pool(error),
    }
}

#[derive(QueryableByName)]
struct NamedMember {
    #[diesel(sql_type = SqlUuid)]
    id: Uuid,
    #[diesel(sql_type = Text)]
    name: String,
}

async fn impact(
    conn: &mut AsyncPgConnection,
    household_id: Uuid,
    before: &SettlementSnapshot,
    after: &SettlementSnapshot,
) -> Result<ReviewImpact, TxError> {
    let names = sql_query(
        "SELECT m.id, m.display_name AS name FROM members m
         JOIN household_members hm ON m.id = hm.member_id WHERE hm.household_id = $1",
    )
    .bind::<SqlUuid, _>(household_id)
    .load::<NamedMember>(conn)
    .await?
    .into_iter()
    .map(|row| (row.id.to_string(), row.name))
    .collect::<BTreeMap<_, _>>();
    Ok(ReviewImpact {
        members: member_impact(&before.confirmed, &after.confirmed, &names),
        shared_before_yen: before.confirmed.shared_carry_yen,
        shared_after_yen: after.confirmed.shared_carry_yen,
        unknown_before_yen: before.confirmed.unknown_payer_yen,
        unknown_after_yen: after.confirmed.unknown_payer_yen,
        pending: Some(PendingImpact {
            members: member_impact(&before.pending.known, &after.pending.known, &names),
            before: before.pending_totals(),
            after: after.pending_totals(),
        }),
    })
}

fn member_impact(
    before: &ActualSettlement,
    after: &ActualSettlement,
    names: &BTreeMap<String, String>,
) -> Vec<MemberImpact> {
    before
        .members
        .keys()
        .chain(after.members.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| MemberImpact {
            member_id: id.clone(),
            member_name: names
                .get(id)
                .cloned()
                .unwrap_or_else(|| "不明なメンバー".to_owned()),
            before_yen: before.members.get(id).map_or(0, |line| line.net_yen),
            after_yen: after.members.get(id).map_or(0, |line| line.net_yen),
        })
        .collect()
}

fn encode_json<T: Serialize>(data: T) -> Result<serde_json::Value, TxError> {
    serde_json::to_value(data).map_err(|_| rejected(McpReviewError::Persistence))
}

fn render_summary(preview: &ReviewPreview) -> String {
    use std::fmt::Write;

    // 店名・家計簿名に制御文字があると承認画面で別の項目に見えるため、値は引用して1行に表示する。
    let mut summary = format!(
        "{:?}で{}（{}件、合計{}円）",
        preview.household_name,
        preview.action.action_text(),
        preview.count,
        preview.total_yen,
    );
    let dates = preview
        .purchases
        .iter()
        .map(|row| horse_postgres_common::tokyo_period_start(row.occurred_at));
    if preview.uses_compact_selection() {
        if let (Some(first), Some(last)) = (dates.clone().min(), dates.max()) {
            let _ = write!(summary, "\n購入日: {first}〜{last}");
        }
        let _ = write!(summary, "\n選択ID: {}", preview.selection_fingerprint());
    } else {
        for (row, date) in preview.purchases.iter().zip(dates) {
            let _ = write!(
                summary,
                "\n{} {:?} {}円",
                date, row.merchant, row.amount_yen
            );
        }
    }
    let impact = &preview.impact;
    let confirmed_changes = impact
        .members
        .iter()
        .filter(|member| member.before_yen != member.after_yen);
    if confirmed_changes.clone().next().is_none()
        && impact.shared_before_yen == impact.shared_after_yen
        && impact.unknown_before_yen == impact.unknown_after_yen
    {
        summary.push_str("\n確定済みの精算: 変更なし");
    } else {
        summary.push_str("\n確定済みの精算");
        for member in confirmed_changes {
            let _ = write!(
                summary,
                "\n{:?}の未精算額: {}円 → {}円",
                member.member_name, member.before_yen, member.after_yen
            );
        }
        if impact.shared_before_yen != impact.shared_after_yen {
            let _ = write!(
                summary,
                "\n共用口座の余り: {}円 → {}円",
                impact.shared_before_yen, impact.shared_after_yen
            );
        }
        if impact.unknown_before_yen != impact.unknown_after_yen {
            let _ = write!(
                summary,
                "\n支払元不明: {}円 → {}円",
                impact.unknown_before_yen, impact.unknown_after_yen
            );
        }
    }

    if let Some(pending) = &impact.pending {
        let (before, after) = (&pending.before, &pending.after);
        let _ = write!(
            summary,
            "\n未確認の見込み: {}件・{}円 → {}件・{}円",
            before.count, before.total_yen, after.count, after.total_yen
        );
        for member in pending
            .members
            .iter()
            .filter(|member| member.before_yen != member.after_yen)
        {
            let _ = write!(
                summary,
                "\n{:?}の見込み差引: {}円 → {}円",
                member.member_name, member.before_yen, member.after_yen
            );
        }
        if before.shared_expenses_yen != after.shared_expenses_yen {
            let _ = write!(
                summary,
                "\n共用口座払いの見込み: {}円 → {}円",
                before.shared_expenses_yen, after.shared_expenses_yen
            );
        }
        if before.unknown_payer_yen != 0 || after.unknown_payer_yen != 0 {
            let _ = write!(
                summary,
                "\n支払元不明の未確認分: {}円 → {}円",
                before.unknown_payer_yen, after.unknown_payer_yen
            );
        }
        if before.missing_burden_count != 0 || after.missing_burden_count != 0 {
            let _ = write!(
                summary,
                "\n負担未設定: {}件 → {}件",
                before.missing_burden_count, after.missing_burden_count
            );
        }
    }
    summary
}
