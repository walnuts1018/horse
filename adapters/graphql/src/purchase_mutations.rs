use async_graphql::{
    ComplexObject, Context, Enum, ID, InputObject, Interface, Result, SimpleObject, Union,
};
use bookkeeping_application::simple_purchase::{
    CorrectRecordedPurchase, EditPendingPurchase, RecordSimplePurchase, RecordedItemAllocation,
    SimplePurchaseDetails,
};
use bookkeeping_domain::purchase_commands::{
    CategoryId, CreatePurchaseCommand, CreatePurchaseItem, CreatePurchasePayment, DatePrecision,
    ExistingItemAllocationEdit, Measure, PrintedUnitPrice, ProductVariantId,
    PurchaseAllocationEdit, PurchaseAllocationWeight, PurchaseOccurredAt,
    PurchaseOrigin as WorkflowPurchaseOrigin, QuantityUnit, ReceiptCandidateId,
    RequestedPurchaseAllocation, SourceDocumentId,
};
use bookkeeping_domain::{
    AccountId, ItemId, MemberId, PoolId, PurchaseId, purchase_payer::PurchasePayer,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    DateTime, Long, MutationErrorCode, account_mutations::AccountObject,
    member_allocation::MemberAllocationInput,
};

#[derive(Clone, Debug, InputObject)]
pub struct CreatePurchaseInput {
    pub idempotency_key: String,
    pub household_id: ID,
    pub occurred_at: DateTime,
    pub date_precision: Option<PurchaseDatePrecision>,
    pub merchant: String,
    pub origin: Option<PurchaseOrigin>,
    pub payment_allocations: Option<Vec<CreatePurchasePaymentInput>>,
    pub recording: Option<PurchaseRecordingInput>,
    pub source_document_id: Option<String>,
    pub source_reference: Option<String>,
    pub receipt_candidate_id: Option<String>,
    pub manual_amount_override_reason: Option<String>,
    pub items: Vec<PurchaseItemInput>,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PurchaseDatePrecision {
    DateTime,
    DateOnly,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PurchaseOrigin {
    Ai,
    Manual,
    Unknown,
}

#[derive(Clone, Debug, InputObject)]
pub struct PurchaseItemInput {
    pub name: String,
    pub amount_yen: Long,
    pub quantity: Option<CreatePurchaseQuantityInput>,
    pub printed_unit_price: Option<CreatePurchasePrintedUnitPriceInput>,
    pub category_id: Option<ID>,
    pub product_variant_id: Option<ID>,
    pub allocations: Option<Vec<CreatePurchaseAllocationInput>>,
    pub member_allocations: Option<Vec<MemberAllocationInput>>,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PurchasePayerKind {
    Member,
    Shared,
    Unknown,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct EffectivePurchaseSettlement {
    pub payer: PurchasePayerObject,
    pub total_yen: Long,
    pub member_amounts: Vec<EffectivePurchaseMemberAmount>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct EffectivePurchaseMemberAmount {
    pub member_id: ID,
    pub amount_yen: Long,
}

#[derive(Clone, Debug, SimpleObject)]
#[graphql(name = "PurchasePayer")]
pub struct PurchasePayerObject {
    pub kind: PurchasePayerKind,
    pub member_id: Option<ID>,
}

impl From<PurchasePayer> for PurchasePayerObject {
    fn from(value: PurchasePayer) -> Self {
        match value {
            PurchasePayer::Member(id) => Self {
                kind: PurchasePayerKind::Member,
                member_id: Some(encode_node_id("Member", id)),
            },
            PurchasePayer::Shared => Self {
                kind: PurchasePayerKind::Shared,
                member_id: None,
            },
            PurchasePayer::Unknown => Self {
                kind: PurchasePayerKind::Unknown,
                member_id: None,
            },
        }
    }
}

#[derive(Clone, Debug, InputObject, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchasePayerInput {
    pub kind: PurchasePayerKind,
    pub member_id: Option<ID>,
}

#[derive(Clone, Debug, InputObject, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseRecordingInput {
    pub payer: Option<PurchasePayerInput>,
    pub payment_identifier: Option<String>,
    pub member_allocations: Option<Vec<MemberAllocationInput>>,
}

#[derive(Clone, Debug, InputObject)]
pub struct CreatePurchasePaymentInput {
    pub payment_account_id: ID,
    pub amount_yen: Long,
}

#[derive(Clone, Debug, InputObject)]
pub struct CreatePurchaseQuantityInput {
    pub numerator: String,
    pub denominator: String,
    pub unit: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct CreatePurchasePrintedUnitPriceInput {
    pub amount_yen: Long,
    pub basis: CreatePurchaseQuantityInput,
}

#[derive(Clone, Debug, InputObject)]
pub struct CreatePurchaseAllocationInput {
    pub pool_id: ID,
    pub weight: Long,
}

#[derive(Clone, Debug, InputObject)]
pub struct PostPurchaseInput {
    pub purchase_id: ID,
    pub expected_revision: i32,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseMutationUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
#[graphql(name = "Purchase", complex)]
pub struct PurchaseObject {
    pub id: ID,
    pub household_id: ID,
    pub occurred_at: DateTime,
    pub date_precision: PurchaseDatePrecision,
    pub merchant: String,
    pub origin: PurchaseOrigin,
    pub has_evidence: bool,
    pub source_kinds: Vec<SourceKind>,
    pub payment_allocations: Vec<PurchasePayment>,
    pub payer: Option<PurchasePayerObject>,
    pub recorded_adjustments: Vec<RecordedPurchaseAdjustment>,
    pub effective_settlement: Option<EffectivePurchaseSettlement>,
    pub items: Vec<PurchaseItem>,
    pub correction_amount_yen: Long,
    pub correction_count: i32,
    pub remaining_refundable_amount_yen: Long,
    pub total_yen: Long,
    pub currency: String,
    pub revision: i32,
    pub status: PurchaseStatus,
    pub review_status: ReviewPurchaseStatus,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    #[graphql(skip)]
    pub purchase_uuid: Uuid,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RecordedPurchaseAdjustment {
    pub id: ID,
    pub cancelled_item_id: Option<ID>,
    pub occurred_at: DateTime,
    pub amount_delta_yen: Long,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum SourceKind {
    Receipt,
    Order,
    Email,
    Card,
    Bank,
}

impl TryFrom<&str> for SourceKind {
    type Error = &'static str;

    fn try_from(value: &str) -> std::result::Result<Self, Self::Error> {
        match value.to_ascii_lowercase().as_str() {
            "receipt" => Ok(Self::Receipt),
            "order" => Ok(Self::Order),
            "email" => Ok(Self::Email),
            "card" => Ok(Self::Card),
            "bank" => Ok(Self::Bank),
            _ => Err("invalid source kind"),
        }
    }
}
#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum PurchaseStatus {
    Draft,
    Posted,
    Closed,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct PurchasePayment {
    pub payment_account_id: ID,
    pub account: AccountObject,
    pub amount_yen: Long,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseItem {
    pub id: ID,
    pub name: String,
    pub amount_yen: Long,
    pub remaining_refundable_amount_yen: Long,
    pub currency: String,
    pub quantity: Option<PurchaseQuantity>,
    pub printed_unit_price: Option<PrintedUnitPriceObject>,
    pub effective_unit_price: Option<EffectiveUnitPrice>,
    pub category_id: Option<ID>,
    pub product_variant_id: Option<ID>,
    pub allocations: Vec<PurchaseItemAllocation>,
    pub member_allocations: Vec<MemberPurchaseAllocation>,
    pub tags: Vec<crate::catalog_mutations::Tag>,
    pub revision: i32,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseQuantity {
    pub numerator: String,
    pub denominator: String,
    pub unit: String,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PrintedUnitPriceObject {
    pub amount_yen: Long,
    pub basis: PurchaseQuantity,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct EffectiveUnitPrice {
    pub numerator_yen: String,
    pub denominator_yen: String,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct MemberPurchaseAllocation {
    pub member_id: ID,
    pub weight: i32,
    pub amount_yen: Long,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseItemAllocation {
    pub pool_id: ID,
    pub pool_name: String,
    pub weight: Long,
    pub amount_yen: Long,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseCorrectionConnection {
    pub edges: Vec<PurchaseCorrectionEdge>,
    pub page_info: crate::pagination::PageInfo,
    pub total_count: i32,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PurchaseCorrectionEdge {
    pub cursor: String,
    pub node: PurchaseCorrection,
}
#[derive(Clone, Debug, Interface)]
#[graphql(
    field(name = "id", ty = "&ID"),
    field(name = "amount_delta_yen", ty = "&Long"),
    field(name = "reason", ty = "&String"),
    field(name = "occurred_at", ty = "&DateTime"),
    field(name = "settlement_month", ty = "&crate::policy_mutations::YearMonth"),
    field(name = "payment_allocations", ty = "&Vec<PurchasePayment>")
)]
pub enum PurchaseCorrection {
    Wide(PurchaseWideCorrection),
    Item(PurchaseItemCorrection),
}
#[derive(Clone, Debug, SimpleObject)]
#[graphql(name = "PurchaseWideCorrection")]
pub struct PurchaseWideCorrection {
    pub id: ID,
    pub amount_delta_yen: Long,
    pub reason: String,
    pub occurred_at: DateTime,
    pub settlement_month: crate::policy_mutations::YearMonth,
    pub payment_allocations: Vec<PurchasePayment>,
}
#[derive(Clone, Debug, SimpleObject)]
#[graphql(name = "PurchaseItemCorrection")]
pub struct PurchaseItemCorrection {
    pub id: ID,
    pub item_id: ID,
    pub amount_delta_yen: Long,
    pub reason: String,
    pub occurred_at: DateTime,
    pub settlement_month: crate::policy_mutations::YearMonth,
    pub payment_allocations: Vec<PurchasePayment>,
}
#[ComplexObject]
impl PurchaseObject {
    async fn corrections(
        &self,
        ctx: &Context<'_>,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<PurchaseCorrectionConnection> {
        crate::purchase_correction_query::graphql_purchase_corrections(
            ctx,
            encode_node_id("Purchase", self.purchase_uuid),
            first,
            after,
        )
        .await
    }
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CreatePurchaseSuccess {
    pub result: PurchaseObject,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct CreateAndPostPurchaseSuccess {
    pub result: PurchaseObject,
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PostPurchaseSuccess {
    pub result: PurchaseObject,
}

#[derive(Union)]
pub enum CreatePurchaseResult {
    Success(Box<CreatePurchaseSuccess>),
    UserError(CreatePurchaseUserError),
}
#[derive(Clone, Debug, SimpleObject)]
pub struct CreatePurchaseUserError {
    pub code: MutationErrorCode,
    pub message: String,
}
#[derive(Union)]
pub enum CreateAndPostPurchaseResult {
    Success(Box<CreateAndPostPurchaseSuccess>),
    UserError(CreateAndPostPurchaseUserError),
}
#[derive(Clone, Debug, SimpleObject)]
pub struct CreateAndPostPurchaseUserError {
    pub code: MutationErrorCode,
    pub message: String,
}
#[derive(Union)]
pub enum PostPurchaseResult {
    Success(Box<PostPurchaseSuccess>),
    UserError(PostPurchaseUserError),
}
#[derive(Clone, Debug, SimpleObject)]
pub struct PostPurchaseUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum ReviewPurchaseDecision {
    Confirm,
    Reject,
    Delete,
    Reopen,
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum ReviewPurchaseStatus {
    Pending,
    Confirmed,
    Rejected,
    Deleted,
}

impl From<bookkeeping_domain::review::ReviewStatus> for ReviewPurchaseStatus {
    fn from(status: bookkeeping_domain::review::ReviewStatus) -> Self {
        match status {
            bookkeeping_domain::review::ReviewStatus::Pending => Self::Pending,
            bookkeeping_domain::review::ReviewStatus::Confirmed => Self::Confirmed,
            bookkeeping_domain::review::ReviewStatus::Rejected => Self::Rejected,
            bookkeeping_domain::review::ReviewStatus::Deleted => Self::Deleted,
        }
    }
}

impl From<ReviewPurchaseStatus> for bookkeeping_domain::review::ReviewStatus {
    fn from(status: ReviewPurchaseStatus) -> Self {
        match status {
            ReviewPurchaseStatus::Pending => Self::Pending,
            ReviewPurchaseStatus::Confirmed => Self::Confirmed,
            ReviewPurchaseStatus::Rejected => Self::Rejected,
            ReviewPurchaseStatus::Deleted => Self::Deleted,
        }
    }
}

#[derive(Clone, Debug, InputObject)]
pub struct ReviewPurchaseInput {
    purchase_id: ID,
    expected_revision: i32,
    idempotency_key: String,
    decision: ReviewPurchaseDecision,
    #[graphql(default)]
    confirm_unknown_payment: bool,
    payer: Option<PurchasePayerInput>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct ReviewPurchaseSuccess {
    purchase_id: ID,
    revision: i32,
    review_status: ReviewPurchaseStatus,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct ReviewPurchaseUserError {
    pub(crate) code: MutationErrorCode,
    pub(crate) message: String,
}

#[derive(Union)]
pub enum ReviewPurchaseResult {
    Success(ReviewPurchaseSuccess),
    UserError(ReviewPurchaseUserError),
}

pub async fn review_purchase(
    ctx: &Context<'_>,
    input: ReviewPurchaseInput,
) -> Result<ReviewPurchaseResult> {
    use bookkeeping_application::purchase_mutations::{
        PurchaseMutationHandler, ReviewPurchaseCommand, ReviewPurchaseDecision as Decision,
        ReviewPurchaseRejection as Rejection,
    };
    use bookkeeping_application::workflow_failure::WorkflowFailure;

    let actor = crate::actor(ctx)?;
    let purchase_id = match decode_node_id(&input.purchase_id, "Purchase") {
        Ok(id) => id,
        Err(_) => {
            return Ok(review_error(
                MutationErrorCode::BadInput,
                "会計IDを確認してください。",
            ));
        }
    };
    if !(1..i32::MAX).contains(&input.expected_revision) {
        return Ok(review_error(
            MutationErrorCode::BadInput,
            "会計の版番号を確認してください。",
        ));
    }
    let (decision, decision_tag) = match input.decision {
        ReviewPurchaseDecision::Confirm => (
            Decision::Confirm {
                confirm_unknown_payment: input.confirm_unknown_payment,
            },
            0,
        ),
        ReviewPurchaseDecision::Reject
            if !input.confirm_unknown_payment && input.payer.is_none() =>
        {
            (Decision::Reject, 1)
        }
        ReviewPurchaseDecision::Reopen
            if !input.confirm_unknown_payment && input.payer.is_none() =>
        {
            (Decision::Reopen, 2)
        }
        ReviewPurchaseDecision::Delete
            if !input.confirm_unknown_payment && input.payer.is_none() =>
        {
            (Decision::Delete, 3)
        }
        ReviewPurchaseDecision::Reject
        | ReviewPurchaseDecision::Delete
        | ReviewPurchaseDecision::Reopen => {
            return Ok(review_error(
                MutationErrorCode::BadInput,
                "この操作では支払元を変更できません。",
            ));
        }
    };
    let mut hasher = Sha256::new();
    hasher.update(actor.0.as_bytes());
    hasher.update(purchase_id.as_bytes());
    hasher.update(input.expected_revision.to_be_bytes());
    hasher.update([decision_tag, u8::from(input.confirm_unknown_payment)]);
    let payer = match input.payer.as_ref().map(parse_payer).transpose() {
        Ok(payer) => payer,
        Err(_) => {
            return Ok(review_error(
                MutationErrorCode::BadInput,
                "支払元を確認してください。",
            ));
        }
    };
    if let Some(input_payer) = input.payer {
        hasher.update(serde_json::to_vec(&input_payer).map_err(crate::internal_error)?);
    }
    let handler = ctx.data::<std::sync::Arc<dyn PurchaseMutationHandler>>()?;
    let result = handler
        .review_purchase(ReviewPurchaseCommand {
            actor_id: actor.0,
            purchase_id,
            expected_revision: i64::from(input.expected_revision),
            decision,
            payer,
            idempotency_key: input.idempotency_key,
            request_fingerprint: hasher.finalize().into(),
        })
        .await;
    match result {
        Ok(outcome) => Ok(ReviewPurchaseResult::Success(ReviewPurchaseSuccess {
            purchase_id: encode_node_id("Purchase", outcome.purchase_id),
            revision: i32::try_from(outcome.revision).map_err(crate::internal_error)?,
            review_status: outcome.status.into(),
        })),
        Err(WorkflowFailure::NotFound) => Ok(review_error(
            MutationErrorCode::NotFound,
            "対象の会計が見つかりません。",
        )),
        Err(WorkflowFailure::Conflict) => Ok(review_error(
            MutationErrorCode::Conflict,
            "最新の会計を読み込んでから再試行してください。",
        )),
        Err(WorkflowFailure::Decision(rejection)) => {
            let (code, message) = match rejection {
                Rejection::ClosedPeriod => (
                    MutationErrorCode::Conflict,
                    "締め済み期間の会計は訂正仕訳で変更してください。",
                ),
                Rejection::InvalidInput => {
                    (MutationErrorCode::BadInput, "入力を確認してください。")
                }
                Rejection::MissingItems => (
                    MutationErrorCode::BadInput,
                    "会計に品目を追加してください。",
                ),
                Rejection::AllocationMismatch => (
                    MutationErrorCode::BadInput,
                    "品目の負担配分と金額を一致させてください。",
                ),
                Rejection::PaymentMismatch => (
                    MutationErrorCode::BadInput,
                    "決済の合計と品目の合計を一致させてください。",
                ),
                Rejection::UnknownPayment => (
                    MutationErrorCode::BadInput,
                    "決済を入力するか、支払い方法が未確認であることを明示してください。",
                ),
            };
            Ok(review_error(code, message))
        }
        Err(WorkflowFailure::Infrastructure(error)) => Err(crate::internal_error(error)),
    }
}

fn review_error(code: MutationErrorCode, message: &str) -> ReviewPurchaseResult {
    ReviewPurchaseResult::UserError(ReviewPurchaseUserError {
        code,
        message: message.to_owned(),
    })
}

pub async fn create_purchase(
    ctx: &Context<'_>,
    input: CreatePurchaseInput,
) -> Result<CreatePurchaseResult> {
    let actor = crate::actor(ctx)?;
    let parsed = match parse_create_input(actor.0, input) {
        Ok(value) => value,
        Err(error) => return Ok(error.into()),
    };
    if parsed.recording.is_some() {
        return Ok(bad_input().into());
    }
    let purchase_query = ctx.data::<std::sync::Arc<
        dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery,
    >>()?;
    let workflow_command =
        bookkeeping_application::create_purchase_workflow::CreatePurchaseWorkflowCommand {
            household_id: parsed.household_id,
            actor_id: MemberId::new(actor.0.to_string()).expect("UUID is nonempty"),
            purchase: parsed.command,
            persistence:
                bookkeeping_application::create_and_post_purchase::CreatePurchasePersistence {
                    household_id: parsed.persistence.household_id,
                    actor_id: parsed.persistence.actor_id,
                    idempotency_key: parsed.persistence.idempotency_key,
                    request_fingerprint: parsed.persistence.request_fingerprint,
                },
        };
    let handler =
        ctx.data::<std::sync::Arc<
            dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler,
        >>()?;
    let persisted = match handler.create_purchase(workflow_command).await {
        Ok(value) => value,
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Decision(
            bookkeeping_application::purchase_mutations::CreatePurchaseRejection::InvalidInput
            | bookkeeping_application::purchase_mutations::CreatePurchaseRejection::Domain(_),
        )) => {
            return Ok(bad_input().into());
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::NotFound) => {
            return Ok(not_found().into());
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Conflict) => {
            return Ok(conflict().into());
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Infrastructure(error)) => {
            return Err(crate::internal_error(error));
        }
    };
    Ok(Box::new(CreatePurchaseSuccess {
        result: purchase_result(
            &**purchase_query,
            actor.0,
            parsed.household_id,
            &persisted.purchase_id,
        )
        .await?,
    })
    .into())
}

#[derive(Clone, Debug, InputObject)]
pub struct CorrectRecordedPurchaseInput {
    household_id: ID,
    purchase_id: ID,
    expected_revision: i32,
    idempotency_key: String,
    replacement_total_yen: Long,
    payer: Option<PurchasePayerInput>,
    member_allocations: Option<Vec<MemberAllocationInput>>,
    reason: String,
}

pub async fn correct_recorded_purchase(
    ctx: &Context<'_>,
    input: CorrectRecordedPurchaseInput,
) -> Result<CreatePurchaseResult> {
    use bookkeeping_application::{
        purchase_mutations::PurchaseMutationHandler, workflow_failure::WorkflowFailure,
    };
    let actor = crate::actor(ctx)?;
    let Ok(household_id) = crate::decode_household_id(&input.household_id) else {
        return Ok(bad_input().into());
    };
    let purchase_id = match decode_node_id(&input.purchase_id, "Purchase") {
        Ok(id) => id,
        Err(error) => return Ok(error.into()),
    };
    let payer = match input.payer.as_ref().map(parse_payer).transpose() {
        Ok(value) => value,
        Err(error) => return Ok(error.into()),
    };
    let member_weights = match parse_member_weights(input.member_allocations.as_deref()) {
        Ok(weights) => weights,
        Err(error) => return Ok(error.into()),
    };
    let mut fingerprint = Sha256::new();
    fingerprint.update(actor.0.as_bytes());
    fingerprint.update(purchase_id.as_bytes());
    fingerprint.update(input.expected_revision.to_be_bytes());
    fingerprint.update(input.replacement_total_yen.0.to_be_bytes());
    fingerprint.update(
        serde_json::to_vec(&(&input.payer, &input.member_allocations, &input.reason))
            .map_err(crate::internal_error)?,
    );
    let handler = ctx.data::<std::sync::Arc<dyn PurchaseMutationHandler>>()?;
    match handler
        .correct_recorded_purchase(CorrectRecordedPurchase {
            actor_id: actor.0,
            household_id,
            purchase_id,
            expected_revision: i64::from(input.expected_revision),
            idempotency_key: input.idempotency_key,
            request_fingerprint: fingerprint.finalize().into(),
            replacement_total_yen: input.replacement_total_yen.0,
            payer,
            member_weights,
            reason: input.reason,
        })
        .await
    {
        Ok(_) => {}
        Err(WorkflowFailure::Decision(_)) => return Ok(bad_input().into()),
        Err(WorkflowFailure::NotFound) => return Ok(not_found().into()),
        Err(WorkflowFailure::Conflict) => return Ok(conflict().into()),
        Err(WorkflowFailure::Infrastructure(error)) => return Err(crate::internal_error(error)),
    }
    let query = ctx.data::<std::sync::Arc<
        dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery,
    >>()?;
    Ok(Box::new(CreatePurchaseSuccess {
        result: purchase_result(&**query, actor.0, household_id, &purchase_id.to_string()).await?,
    })
    .into())
}

#[derive(Clone, Debug, InputObject)]
pub struct EditPendingPurchaseInput {
    household_id: ID,
    purchase_id: ID,
    expected_revision: i32,
    idempotency_key: String,
    occurred_at: DateTime,
    date_precision: Option<PurchaseDatePrecision>,
    merchant: String,
    recording: PurchaseRecordingInput,
    items: Vec<EditPendingPurchaseItemInput>,
}

#[derive(Clone, Debug, InputObject)]
pub struct EditPendingPurchaseItemInput {
    id: Option<ID>,
    value: PurchaseItemInput,
}

pub fn parse_purchase_replacement(
    actor_id: Uuid,
    input: EditPendingPurchaseInput,
) -> std::result::Result<EditPendingPurchase, PurchaseMutationUserError> {
    let purchase_id = decode_node_id(&input.purchase_id, "Purchase")?;
    let item_ids = input
        .items
        .iter()
        .map(|item| {
            item.id
                .as_ref()
                .map(|id| decode_node_id(id, "PurchaseItem"))
                .transpose()
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let supplied_allocations = input.recording.member_allocations.is_some();
    let existing_items = input
        .items
        .iter()
        .zip(&item_ids)
        .filter_map(|(item, id)| {
            id.map(|id| {
                let allocation = if item.value.member_allocations.is_none() {
                    ExistingItemAllocationEdit::Preserve
                } else {
                    ExistingItemAllocationEdit::Replace
                };
                (id, allocation)
            })
        })
        .collect();
    let mut parsed = parse_create_input(
        actor_id,
        CreatePurchaseInput {
            idempotency_key: input.idempotency_key,
            household_id: input.household_id,
            occurred_at: input.occurred_at,
            date_precision: input.date_precision,
            merchant: input.merchant,
            origin: None,
            payment_allocations: None,
            recording: Some(input.recording),
            source_document_id: None,
            source_reference: None,
            receipt_candidate_id: None,
            manual_amount_override_reason: None,
            items: input.items.into_iter().map(|item| item.value).collect(),
        },
    )?;
    let mut details = parsed.recording.ok_or_else(bad_input)?;
    let allocation_edit = PurchaseAllocationEdit::from_request(
        supplied_allocations.then(|| std::mem::take(&mut details.allocations)),
    );
    parsed.command.purchase_id =
        PurchaseId::new(purchase_id.to_string()).expect("UUID is nonempty");
    let mut fingerprint = Sha256::new();
    fingerprint.update(actor_id.as_bytes());
    fingerprint.update(purchase_id.as_bytes());
    fingerprint.update(input.expected_revision.to_be_bytes());
    fingerprint.update(parsed.persistence.request_fingerprint);
    for (item, id) in parsed.command.items.iter_mut().zip(item_ids) {
        fingerprint.update(id.unwrap_or_default().as_bytes());
        if let Some(id) = id {
            item.item_id = ItemId::new(id.to_string()).expect("UUID is nonempty");
        }
    }
    Ok(EditPendingPurchase {
        submitted: RecordSimplePurchase {
            actor_id,
            household_id: parsed.household_id,
            idempotency_key: parsed.persistence.idempotency_key,
            request_fingerprint: fingerprint.finalize().into(),
            purchase: parsed.command,
            details,
        },
        expected_revision: i64::from(input.expected_revision),
        allocation_edit,
        existing_items,
    })
}

pub async fn edit_pending_purchase(
    ctx: &Context<'_>,
    input: EditPendingPurchaseInput,
) -> Result<CreatePurchaseResult> {
    use bookkeeping_application::{
        purchase_mutations::PurchaseMutationHandler,
        workflow_failure::{WorkflowFailure, WorkflowRejection},
    };

    let actor = crate::actor(ctx)?;
    let command = match parse_purchase_replacement(actor.0, input) {
        Ok(command) => command,
        Err(error) => return Ok(error.into()),
    };
    let household_id = command.submitted.household_id;
    let handler = ctx.data::<std::sync::Arc<dyn PurchaseMutationHandler>>()?;
    let recorded = match handler.edit_pending_purchase(command).await {
        Ok(recorded) => recorded,
        Err(WorkflowFailure::Decision(WorkflowRejection::ActiveAllocationRequired)) => {
            return Ok(PurchaseMutationUserError {
                code: MutationErrorCode::BadInput,
                message: "負担の既定値に在籍を終了したメンバーが含まれています。品目の負担に在籍中のメンバーを指定してください。".to_owned(),
            }
            .into());
        }
        Err(WorkflowFailure::Decision(WorkflowRejection::InvalidInput)) => {
            return Ok(bad_input().into());
        }
        Err(WorkflowFailure::NotFound) => return Ok(not_found().into()),
        Err(WorkflowFailure::Conflict) => return Ok(conflict().into()),
        Err(WorkflowFailure::Infrastructure(error)) => return Err(crate::internal_error(error)),
    };
    let query = ctx.data::<std::sync::Arc<
        dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery,
    >>()?;
    Ok(Box::new(CreatePurchaseSuccess {
        result: purchase_result(&**query, actor.0, household_id, &recorded.purchase_id).await?,
    })
    .into())
}

pub async fn create_and_post_purchase(
    ctx: &Context<'_>,
    input: CreatePurchaseInput,
) -> Result<CreateAndPostPurchaseResult> {
    let actor = crate::actor(ctx)?;
    let parsed = match parse_create_input(actor.0, input) {
        Ok(value) => value,
        Err(error) => return Ok(error.into()),
    };
    let purchase_query = ctx.data::<std::sync::Arc<
        dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery,
    >>()?;
    let handler =
        ctx.data::<std::sync::Arc<
            dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler,
        >>()?;
    if let Some(details) = parsed.recording {
        let recorded = match handler
            .record_simple_purchase(RecordSimplePurchase {
                actor_id: actor.0,
                household_id: parsed.household_id,
                idempotency_key: parsed.persistence.idempotency_key,
                request_fingerprint: parsed.persistence.request_fingerprint,
                purchase: parsed.command,
                details,
            })
            .await
        {
            Ok(recorded) => recorded,
            Err(bookkeeping_application::workflow_failure::WorkflowFailure::Decision(_)) => {
                return Ok(bad_input().into());
            }
            Err(bookkeeping_application::workflow_failure::WorkflowFailure::NotFound) => {
                return Ok(not_found().into());
            }
            Err(bookkeeping_application::workflow_failure::WorkflowFailure::Conflict) => {
                return Ok(conflict().into());
            }
            Err(bookkeeping_application::workflow_failure::WorkflowFailure::Infrastructure(
                error,
            )) => {
                return Err(crate::internal_error(error));
            }
        };
        return Ok(Box::new(CreateAndPostPurchaseSuccess {
            result: purchase_result(
                &**purchase_query,
                actor.0,
                parsed.household_id,
                &recorded.purchase_id,
            )
            .await?,
        })
        .into());
    }
    let post_fingerprint = post_fingerprint(parsed.command.purchase_id.as_str(), 1)?;
    let workflow_command =
        bookkeeping_application::create_and_post_purchase::CreateAndPostPurchaseCommand {
            actor_id: parsed.persistence.actor_id,
            household_id: parsed.persistence.household_id,
            idempotency_key: parsed.persistence.idempotency_key,
            create_request_fingerprint: parsed.persistence.request_fingerprint,
            post_request_fingerprint: post_fingerprint,
            purchase: parsed.command,
        };
    let persisted = match handler.create_and_post_purchase(workflow_command).await {
        Ok(value) => value,
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Decision(_)) => {
            return Ok(bad_input().into());
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::NotFound) => {
            return Ok(not_found().into());
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Conflict) => {
            return Ok(conflict().into());
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Infrastructure(error)) => {
            return Err(crate::internal_error(error));
        }
    };
    Ok(Box::new(CreateAndPostPurchaseSuccess {
        result: purchase_result(
            &**purchase_query,
            actor.0,
            parsed.household_id,
            &persisted.purchase_id,
        )
        .await?,
    })
    .into())
}

pub async fn post_purchase(
    ctx: &Context<'_>,
    input: PostPurchaseInput,
) -> Result<PostPurchaseResult> {
    let actor = crate::actor(ctx)?;
    let purchase_id = match decode_node_id(&input.purchase_id, "Purchase") {
        Ok(id) => id,
        Err(_) => return Ok(bad_input().into()),
    };
    if input.expected_revision < 0 || input.idempotency_key.is_empty() {
        return Ok(bad_input().into());
    }
    let fingerprint = post_fingerprint(&purchase_id.to_string(), input.expected_revision)?;
    let purchase_query = ctx.data::<std::sync::Arc<
        dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery,
    >>()?;
    let handler =
        ctx.data::<std::sync::Arc<
            dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler,
        >>()?;
    let result = handler
        .post_purchase(
            bookkeeping_application::post_purchase_entry::PostPurchaseEntryCommand {
                actor_id: actor.0.to_string(),
                purchase_id: purchase_id.to_string(),
                expected_revision: input.expected_revision as u64,
                idempotency_key: input.idempotency_key,
                request_fingerprint: fingerprint,
            },
        )
        .await;
    match result {
        Ok(output) => match output.result {
            bookkeeping_application::post_purchase_entry::PostPurchaseEntryResult::NotFound => {
                Ok(not_found().into())
            }
            bookkeeping_application::post_purchase_entry::PostPurchaseEntryResult::AlreadyPosted(
                value,
            )
            | bookkeeping_application::post_purchase_entry::PostPurchaseEntryResult::Posted(
                value,
            ) => {
                let household_id = output
                    .household_id
                    .ok_or_else(|| crate::internal_error("purchase household was not loaded"))?;
                Ok(Box::new(PostPurchaseSuccess {
                    result: purchase_result(&**purchase_query, actor.0, household_id, &value.purchase_id).await?,
                })
                .into())
            }
        },
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Decision(_)) => {
            Ok(bad_input().into())
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::NotFound) => {
            Ok(not_found().into())
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Conflict) => {
            Ok(conflict().into())
        }
        Err(bookkeeping_application::workflow_failure::WorkflowFailure::Infrastructure(error)) => {
            Err(crate::internal_error(error))
        }
    }
}

struct ParsedCreatePurchase {
    command: CreatePurchaseCommand,
    recording: Option<SimplePurchaseDetails>,
    persistence: bookkeeping_application::create_and_post_purchase::CreatePurchasePersistence,
    household_id: Uuid,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalCreatePurchase {
    idempotency_key: String,
    household_id: String,
    occurred_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    date_precision: Option<String>,
    merchant: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    payment_allocations: Vec<CanonicalPayment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording: Option<PurchaseRecordingInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_document_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_candidate_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    manual_amount_override_reason: Option<String>,
    items: Vec<CanonicalItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalPayment {
    payment_account_id: String,
    amount_yen: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalItem {
    name: String,
    amount_yen: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    quantity: Option<CanonicalQuantity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    printed_unit_price: Option<CanonicalPrintedPrice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    category_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    product_variant_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    allocations: Vec<CanonicalAllocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    member_allocations: Option<Vec<MemberAllocationInput>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalQuantity {
    numerator: String,
    denominator: String,
    unit: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalPrintedPrice {
    amount_yen: i64,
    basis: CanonicalQuantity,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CanonicalAllocation {
    pool_id: String,
    weight: i64,
}

fn parse_create_input(
    actor_id: Uuid,
    input: CreatePurchaseInput,
) -> std::result::Result<ParsedCreatePurchase, PurchaseMutationUserError> {
    let household_id = crate::decode_household_id(&input.household_id).map_err(|_| bad_input())?;
    let occurred_at = input.occurred_at.parse_utc().map_err(|_| bad_input())?;
    let date_precision = input
        .date_precision
        .map(|value| match value {
            PurchaseDatePrecision::DateTime => DatePrecision::DateTime,
            PurchaseDatePrecision::DateOnly => DatePrecision::DateOnly,
        })
        .unwrap_or(DatePrecision::DateTime);
    let origin = input
        .origin
        .map(|value| match value {
            PurchaseOrigin::Ai => WorkflowPurchaseOrigin::AiAssisted,
            PurchaseOrigin::Manual => WorkflowPurchaseOrigin::Manual,
            PurchaseOrigin::Unknown => WorkflowPurchaseOrigin::Unknown,
        })
        .unwrap_or(WorkflowPurchaseOrigin::Manual);
    let purchase_id = PurchaseId::new(Uuid::now_v7().to_string()).expect("UUID is nonempty");
    let mut items = Vec::with_capacity(input.items.len());
    for item in &input.items {
        let category_id = item
            .category_id
            .as_ref()
            .map(|id| decode_node_id(id, "Category").map(CategoryId::new))
            .transpose()?;
        let product_variant_id = item
            .product_variant_id
            .as_ref()
            .map(|id| decode_node_id(id, "ProductVariant").map(ProductVariantId::new))
            .transpose()?;
        let quantity = item
            .quantity
            .as_ref()
            .map(|value| {
                let unit = QuantityUnit::parse(&value.unit).map_err(|_| bad_input())?;
                Measure::new(
                    value.numerator.parse().map_err(|_| bad_input())?,
                    value.denominator.parse().map_err(|_| bad_input())?,
                    unit,
                )
                .map_err(|_| bad_input())
            })
            .transpose()?;
        let printed_unit_price = item
            .printed_unit_price
            .as_ref()
            .map(|value| {
                Ok(PrintedUnitPrice {
                    amount_yen: bookkeeping_domain::Yen::new(value.amount_yen.0)
                        .map_err(|_| bad_input())?,
                    basis: {
                        let unit =
                            QuantityUnit::parse(&value.basis.unit).map_err(|_| bad_input())?;
                        Measure::new(
                            value.basis.numerator.parse().map_err(|_| bad_input())?,
                            value.basis.denominator.parse().map_err(|_| bad_input())?,
                            unit,
                        )
                        .map_err(|_| bad_input())?
                    },
                })
            })
            .transpose()?;
        let allocations = item
            .allocations
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|value| {
                decode_node_id(&value.pool_id, "Pool").and_then(|id| {
                    let weight =
                        PurchaseAllocationWeight::new(value.weight.0).ok_or_else(bad_input)?;
                    Ok(RequestedPurchaseAllocation {
                        pool_id: PoolId::new(id.to_string()).expect("UUID is nonempty"),
                        weight,
                    })
                })
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        items.push(CreatePurchaseItem {
            item_id: ItemId::new(Uuid::now_v7().to_string()).expect("UUID is nonempty"),
            name: item.name.clone(),
            amount_yen: if input.recording.is_some() {
                bookkeeping_domain::RecordedYen::new(item.amount_yen.0)
                    .map_err(|_| bad_input())?
                    .magnitude()
            } else {
                bookkeeping_domain::Yen::new(item.amount_yen.0).map_err(|_| bad_input())?
            },
            category_id,
            product_variant_id,
            quantity,
            printed_unit_price,
            requested_allocations: allocations,
        });
    }
    let payments = input
        .payment_allocations
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|payment| {
            decode_node_id(&payment.payment_account_id, "Account").and_then(|id| {
                bookkeeping_domain::PositiveYen::new(payment.amount_yen.0)
                    .map(|amount_yen| CreatePurchasePayment {
                        account_id: AccountId::new(id.to_string()).expect("UUID is nonempty"),
                        amount_yen,
                    })
                    .map_err(|_| bad_input())
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let recording = input
        .recording
        .as_ref()
        .map(|recording| {
            Ok(SimplePurchaseDetails {
                payer: recording.payer.as_ref().map(parse_payer).transpose()?,
                payment_identifier: recording
                    .payment_identifier
                    .as_ref()
                    .map(|value| value.trim().to_owned()),
                allocations: parse_member_weights(recording.member_allocations.as_deref())?,
                item_allocations: input
                    .items
                    .iter()
                    .map(|item| {
                        Ok(RecordedItemAllocation {
                            amount: bookkeeping_domain::RecordedYen::new(item.amount_yen.0)
                                .map_err(|_| bad_input())?,
                            weights: parse_member_weights(item.member_allocations.as_deref())?,
                        })
                    })
                    .collect::<std::result::Result<_, _>>()?,
            })
        })
        .transpose()?;
    if recording.is_none()
        && input
            .items
            .iter()
            .any(|item| item.member_allocations.is_some())
    {
        return Err(bad_input());
    }
    let canonical = canonical_input(&input);
    let fingerprint: [u8; 32] =
        Sha256::digest(serde_json::to_vec(&canonical).map_err(|_| bad_input())?).into();
    Ok(ParsedCreatePurchase {
        recording,
        command: CreatePurchaseCommand {
            purchase_id,
            occurred_at: PurchaseOccurredAt::new(occurred_at),
            date_precision,
            merchant: input.merchant.clone(),
            origin,
            source_document_id: input
                .source_document_id
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|_| bad_input())?
                .map(SourceDocumentId::new),
            source_reference: input.source_reference.clone(),
            receipt_candidate_id: input
                .receipt_candidate_id
                .as_deref()
                .map(|id| ReceiptCandidateId::new(id.to_owned()).ok_or_else(bad_input))
                .transpose()?,
            manual_amount_override_reason: input.manual_amount_override_reason.clone(),
            items,
            payments,
        },
        persistence: bookkeeping_application::create_and_post_purchase::CreatePurchasePersistence {
            household_id: household_id.to_string(),
            actor_id: actor_id.to_string(),
            idempotency_key: input.idempotency_key,
            request_fingerprint: fingerprint,
        },
        household_id,
    })
}

fn canonical_input(input: &CreatePurchaseInput) -> CanonicalCreatePurchase {
    CanonicalCreatePurchase {
        idempotency_key: input.idempotency_key.clone(),
        household_id: input.household_id.to_string(),
        occurred_at: input.occurred_at.as_str().to_owned(),
        date_precision: input.date_precision.map(|value| {
            match value {
                PurchaseDatePrecision::DateTime => "DATE_TIME",
                PurchaseDatePrecision::DateOnly => "DATE_ONLY",
            }
            .to_owned()
        }),
        merchant: input.merchant.clone(),
        origin: input.origin.map(|value| {
            match value {
                PurchaseOrigin::Ai => "AI",
                PurchaseOrigin::Manual => "MANUAL",
                PurchaseOrigin::Unknown => "UNKNOWN",
            }
            .to_owned()
        }),
        payment_allocations: input
            .payment_allocations
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|value| CanonicalPayment {
                payment_account_id: value.payment_account_id.to_string(),
                amount_yen: value.amount_yen.0,
            })
            .collect(),
        recording: input.recording.clone(),
        source_document_id: input.source_document_id.clone(),
        source_reference: input.source_reference.clone(),
        receipt_candidate_id: input.receipt_candidate_id.clone(),
        manual_amount_override_reason: input.manual_amount_override_reason.clone(),
        items: input
            .items
            .iter()
            .map(|value| CanonicalItem {
                name: value.name.clone(),
                amount_yen: value.amount_yen.0,
                quantity: value.quantity.as_ref().map(|item| CanonicalQuantity {
                    numerator: item.numerator.clone(),
                    denominator: item.denominator.clone(),
                    unit: item.unit.clone(),
                }),
                printed_unit_price: value.printed_unit_price.as_ref().map(|item| {
                    CanonicalPrintedPrice {
                        amount_yen: item.amount_yen.0,
                        basis: CanonicalQuantity {
                            numerator: item.basis.numerator.clone(),
                            denominator: item.basis.denominator.clone(),
                            unit: item.basis.unit.clone(),
                        },
                    }
                }),
                category_id: value.category_id.as_ref().map(|id| id.0.clone()),
                product_variant_id: value.product_variant_id.as_ref().map(|id| id.0.clone()),
                member_allocations: value.member_allocations.clone(),
                allocations: value
                    .allocations
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .map(|allocation| CanonicalAllocation {
                        pool_id: allocation.pool_id.to_string(),
                        weight: allocation.weight.0,
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn parse_payer(
    input: &PurchasePayerInput,
) -> std::result::Result<PurchasePayer, PurchaseMutationUserError> {
    match (input.kind, input.member_id.as_ref()) {
        (PurchasePayerKind::Member, Some(member_id)) => {
            decode_node_id(member_id, "Member").map(PurchasePayer::Member)
        }
        (PurchasePayerKind::Shared, None) => Ok(PurchasePayer::Shared),
        (PurchasePayerKind::Unknown, None) => Ok(PurchasePayer::Unknown),
        _ => Err(bad_input()),
    }
}

fn parse_member_weights(
    input: Option<&[MemberAllocationInput]>,
) -> std::result::Result<Vec<(Uuid, i32)>, PurchaseMutationUserError> {
    input
        .unwrap_or_default()
        .iter()
        .map(|value| {
            let member_id = decode_node_id(&value.member_id, "Member")?;
            Ok((member_id, value.weight))
        })
        .collect()
}

fn decode_node_id(
    value: &ID,
    expected_kind: &str,
) -> std::result::Result<Uuid, PurchaseMutationUserError> {
    crate::node_id::decode_uuid(value.as_str(), expected_kind).map_err(|()| {
        PurchaseMutationUserError {
            code: MutationErrorCode::BadInput,
            message: "invalid node ID".to_owned(),
        }
    })
}

pub(crate) fn decode_purchase_id(value: &ID) -> Result<Uuid> {
    decode_node_id(value, "Purchase")
        .map_err(|_| async_graphql::Error::new("invalid Purchase node ID"))
}

fn encode_node_id(kind: &str, id: Uuid) -> ID {
    crate::node_id::encode_uuid(kind, id)
}

fn post_fingerprint(purchase_id: &str, expected_revision: i32) -> Result<[u8; 32]> {
    #[derive(Serialize)]
    struct Request {
        #[serde(rename = "PurchaseID")]
        purchase_id: String,
        #[serde(rename = "ExpectedRevision")]
        expected_revision: i64,
    }
    let request = Request {
        purchase_id: purchase_id.to_owned(),
        expected_revision: i64::from(expected_revision),
    };
    Ok(Sha256::digest(serde_json::to_vec(&request).map_err(crate::internal_error)?).into())
}

pub(crate) async fn purchase_result(
    query: &dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery,
    actor_id: Uuid,
    household_id: Uuid,
    purchase_id: &str,
) -> Result<PurchaseObject> {
    let purchase_id = Uuid::parse_str(purchase_id).map_err(crate::internal_error)?;
    let projection = query
        .purchase(actor_id, household_id, purchase_id)
        .await
        .map_err(map_purchase_query_error)?;
    PurchaseObject::try_from(projection).map_err(crate::internal_error)
}

fn map_purchase_query_error(
    error: bookkeeping_application::purchase_search_query::PurchaseSearchQueryError,
) -> async_graphql::Error {
    match error {
        bookkeeping_application::purchase_search_query::PurchaseSearchQueryError::HouseholdNotFound => {
            async_graphql::Error::new("not found")
        }
        bookkeeping_application::purchase_search_query::PurchaseSearchQueryError::PurchaseNotFound => {
            async_graphql::Error::new("not found")
        }
        error => crate::internal_error(error),
    }
}

impl TryFrom<bookkeeping_application::purchase_search_query::PurchaseProjection>
    for PurchaseObject
{
    type Error = &'static str;
    fn try_from(
        value: bookkeeping_application::purchase_search_query::PurchaseProjection,
    ) -> std::result::Result<Self, Self::Error> {
        let date_precision = match value.date_precision.as_str() {
            "DATE_TIME" => PurchaseDatePrecision::DateTime,
            "DATE_ONLY" => PurchaseDatePrecision::DateOnly,
            _ => return Err("invalid purchase date precision"),
        };
        let origin = match value.origin.as_str() {
            "AI" => PurchaseOrigin::Ai,
            "MANUAL" => PurchaseOrigin::Manual,
            "UNKNOWN" => PurchaseOrigin::Unknown,
            _ => return Err("invalid purchase origin"),
        };
        let status = match value.status.as_str() {
            "DRAFT" => PurchaseStatus::Draft,
            "POSTED" => PurchaseStatus::Posted,
            "CLOSED" => PurchaseStatus::Closed,
            _ => return Err("invalid purchase status"),
        };
        let source_kinds = value
            .source_kinds
            .iter()
            .map(|kind| SourceKind::try_from(kind.as_str()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let items = value
            .items
            .iter()
            .map(|item| {
                let quantity = item
                    .quantity_numerator
                    .zip(item.quantity_denominator)
                    .zip(item.quantity_unit.clone())
                    .map(|((numerator, denominator), unit)| PurchaseQuantity {
                        numerator: numerator.to_string(),
                        denominator: denominator.to_string(),
                        unit,
                    });
                let printed_unit_price = item
                    .printed_unit_price_yen
                    .zip(item.printed_unit_price_quantity_numerator)
                    .zip(item.printed_unit_price_quantity_denominator)
                    .zip(item.printed_unit_price_unit.clone())
                    .map(
                        |(((amount_yen, numerator), denominator), unit)| PrintedUnitPriceObject {
                            amount_yen: Long(amount_yen),
                            basis: PurchaseQuantity {
                                numerator: numerator.to_string(),
                                denominator: denominator.to_string(),
                                unit,
                            },
                        },
                    );
                let effective_unit_price = item
                    .quantity_numerator
                    .zip(item.quantity_denominator)
                    .and_then(|(numerator, denominator)| {
                        effective_unit_price(item.amount_yen, numerator, denominator)
                    });
                Ok(PurchaseItem {
                    member_allocations: item
                        .member_allocations
                        .iter()
                        .map(|entry| MemberPurchaseAllocation {
                            member_id: encode_node_id("Member", entry.member_id),
                            weight: entry.weight,
                            amount_yen: Long(entry.amount_yen),
                        })
                        .collect(),
                    id: encode_node_id("PurchaseItem", item.id),
                    name: item.name.clone(),
                    amount_yen: Long(item.amount_yen),
                    remaining_refundable_amount_yen: Long(item.remaining_refundable_amount_yen),
                    currency: "JPY".to_owned(),
                    quantity,
                    printed_unit_price,
                    effective_unit_price,
                    category_id: item.category_id.map(|id| encode_node_id("Category", id)),
                    product_variant_id: item
                        .product_variant_id
                        .map(|id| encode_node_id("ProductVariant", id)),
                    allocations: item
                        .allocations
                        .iter()
                        .map(|allocation| PurchaseItemAllocation {
                            pool_id: encode_node_id("Pool", allocation.pool_id),
                            pool_name: allocation.pool_name.clone(),
                            weight: Long(allocation.weight),
                            amount_yen: Long(allocation.amount_yen),
                        })
                        .collect(),
                    tags: item
                        .tags
                        .iter()
                        .map(|(id, name, archived, revision)| {
                            catalog_domain::tag::Tag::reconstitute(
                                id.to_string(),
                                value.household_id.to_string(),
                                name,
                                *archived,
                                *revision,
                            )
                            .map_err(|_| "invalid tag projection")
                            .and_then(|tag| {
                                crate::catalog_mutations::map_tag(tag)
                                    .map_err(|_| "invalid tag projection")
                            })
                        })
                        .collect::<std::result::Result<Vec<_>, &'static str>>()?,
                    revision: i32::try_from(item.revision)
                        .map_err(|_| "purchase item revision out of range")?,
                })
            })
            .collect::<std::result::Result<Vec<_>, &'static str>>()?;
        let payment_allocations = value
            .payments
            .iter()
            .map(|payment| {
                let kind = match payment.account_kind.as_str() {
                    "BANK" => crate::account_mutations::AccountKind::Bank,
                    "CASH" => crate::account_mutations::AccountKind::Cash,
                    "CARD" => crate::account_mutations::AccountKind::Card,
                    "OTHER" => crate::account_mutations::AccountKind::Other,
                    _ => return Err("invalid account kind"),
                };
                Ok(PurchasePayment {
                    payment_account_id: encode_node_id("Account", payment.account_id),
                    account: AccountObject {
                        id: encode_node_id("Account", payment.account_id),
                        name: payment.account_name.clone(),
                        kind,
                        card_last4: payment.account_card_last4.clone(),
                        pool_id: payment.account_pool_id.map(|id| encode_node_id("Pool", id)),
                    },
                    amount_yen: Long(payment.amount_yen),
                })
            })
            .collect::<std::result::Result<Vec<_>, &'static str>>()?;
        Ok(Self {
            payer: value.payer.map(Into::into),
            effective_settlement: value.effective_settlement.map(|settlement| {
                EffectivePurchaseSettlement {
                    payer: settlement.payer.into(),
                    total_yen: Long(settlement.total_yen),
                    member_amounts: settlement
                        .member_amounts
                        .into_iter()
                        .map(|(member, amount)| EffectivePurchaseMemberAmount {
                            member_id: encode_node_id("Member", member),
                            amount_yen: Long(amount),
                        })
                        .collect(),
                }
            }),
            recorded_adjustments: value
                .recorded_adjustments
                .into_iter()
                .map(|value| RecordedPurchaseAdjustment {
                    cancelled_item_id: value
                        .cancelled_item_id
                        .map(|id| encode_node_id("PurchaseItem", id)),
                    id: ID(value.id.to_string()),
                    occurred_at: value.occurred_at.into(),
                    amount_delta_yen: Long(value.amount_delta_yen),
                    reason: value.reason,
                })
                .collect(),

            id: encode_node_id("Purchase", value.id),
            household_id: encode_node_id("Household", value.household_id),
            occurred_at: value.occurred_at.into(),
            date_precision,
            merchant: value.merchant,
            origin,
            has_evidence: value.has_evidence,
            source_kinds,
            payment_allocations,
            items,
            correction_amount_yen: Long(value.correction_amount_yen),
            correction_count: i32::try_from(value.correction_count)
                .map_err(|_| "purchase correction count out of range")?,
            remaining_refundable_amount_yen: Long(value.remaining_refundable_amount_yen),
            total_yen: Long(value.total_yen),
            currency: "JPY".to_owned(),
            revision: i32::try_from(value.revision)
                .map_err(|_| "purchase revision out of range")?,
            status,
            review_status: value.review_status.into(),
            created_at: value.created_at.into(),
            updated_at: value.updated_at.into(),
            purchase_uuid: value.id,
        })
    }
}

pub(crate) fn purchase_projection(
    value: cross_context_application::subscriptions::PurchaseSnapshot,
) -> std::result::Result<PurchaseObject, &'static str> {
    PurchaseObject::try_from(bookkeeping_application::purchase_search_query::PurchaseProjection {
        payer: None,
        recorded_adjustments: Vec::new(),
        effective_settlement: None,
        id: value.id,
        household_id: value.household_id,
        occurred_at: value.occurred_at,
        date_precision: value.date_precision,
        merchant: value.merchant,
        origin: value.origin,
        status: value.status,
        review_status: value.review_status,
        revision: value.revision,
        created_at: value.created_at,
        updated_at: value.updated_at,
        has_evidence: value.has_evidence,
        source_kinds: value.source_kinds,
        total_yen: value.total_yen,
        correction_amount_yen: value.correction_amount_yen,
        correction_count: value.correction_count,
        remaining_refundable_amount_yen: value.remaining_refundable_amount_yen,
        items: value
            .items
            .into_iter()
            .map(|item| bookkeeping_application::purchase_search_query::PurchaseItemProjection {
                member_allocations: Vec::new(),
                id: item.id,
                name: item.name,
                amount_yen: item.amount_yen,
                category_id: item.category_id,
                product_variant_id: item.product_variant_id,
                revision: item.revision,
                quantity_numerator: item.quantity_numerator,
                quantity_denominator: item.quantity_denominator,
                quantity_unit: item.quantity_unit,
                printed_unit_price_yen: item.printed_unit_price_yen,
                printed_unit_price_quantity_numerator: item.printed_unit_price_quantity_numerator,
                printed_unit_price_quantity_denominator: item
                    .printed_unit_price_quantity_denominator,
                printed_unit_price_unit: item.printed_unit_price_unit,
                allocations: item
                    .allocations
                    .into_iter()
                    .map(|allocation| {
                        bookkeeping_application::purchase_search_query::PurchaseItemAllocationProjection {
                            pool_id: allocation.pool_id,
                            pool_name: allocation.pool_name,
                            weight: allocation.weight,
                            amount_yen: allocation.amount_yen,
                        }
                    })
                    .collect(),
                tags: item.tags,
                remaining_refundable_amount_yen: item.remaining_refundable_amount_yen,
            })
            .collect(),
        payments: value
            .payments
            .into_iter()
            .map(
                |payment| bookkeeping_application::purchase_search_query::PurchasePaymentProjection {
                    account_id: payment.account_id,
                    account_name: payment.account_name,
                    account_kind: payment.account_kind,
                    account_card_last4: payment.account_card_last4,
                    account_pool_id: payment.account_pool_id,
                    amount_yen: payment.amount_yen,
                },
            )
            .collect(),
    })
}

fn effective_unit_price(
    amount: i64,
    numerator: i64,
    denominator: i64,
) -> Option<EffectiveUnitPrice> {
    if amount < 0 || numerator <= 0 || denominator <= 0 {
        return None;
    }
    let mut n = i128::from(amount).checked_mul(i128::from(denominator))?;
    let mut d = i128::from(numerator);
    let gcd = gcd(n, d);
    n /= gcd;
    d /= gcd;
    Some(EffectiveUnitPrice {
        numerator_yen: n.to_string(),
        denominator_yen: d.to_string(),
    })
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

fn bad_input() -> PurchaseMutationUserError {
    PurchaseMutationUserError {
        code: MutationErrorCode::BadInput,
        message: "入力を確認してください。".to_owned(),
    }
}
fn not_found() -> PurchaseMutationUserError {
    PurchaseMutationUserError {
        code: MutationErrorCode::NotFound,
        message: "対象が見つかりません。".to_owned(),
    }
}
fn conflict() -> PurchaseMutationUserError {
    PurchaseMutationUserError {
        code: MutationErrorCode::Conflict,
        message: "最新の状態を読み込んでから再試行してください。".to_owned(),
    }
}

impl From<PurchaseMutationUserError> for CreatePurchaseResult {
    fn from(value: PurchaseMutationUserError) -> Self {
        Self::UserError(CreatePurchaseUserError {
            code: value.code,
            message: value.message,
        })
    }
}
impl From<PurchaseMutationUserError> for CreateAndPostPurchaseResult {
    fn from(value: PurchaseMutationUserError) -> Self {
        Self::UserError(CreateAndPostPurchaseUserError {
            code: value.code,
            message: value.message,
        })
    }
}
impl From<PurchaseMutationUserError> for PostPurchaseResult {
    fn from(value: PurchaseMutationUserError) -> Self {
        Self::UserError(PostPurchaseUserError {
            code: value.code,
            message: value.message,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{PurchaseObject, SourceKind};
    use bookkeeping_application::purchase_search_query::PurchaseProjection;
    use bookkeeping_domain::review::ReviewStatus;
    use chrono::{DateTime, Utc};
    use uuid::Uuid;

    #[test]
    fn purchase_projection_accepts_source_document_kinds_from_postgres() {
        let now = DateTime::<Utc>::UNIX_EPOCH;
        let purchase = PurchaseObject::try_from(PurchaseProjection {
            id: Uuid::nil(),
            household_id: Uuid::nil(),
            occurred_at: now,
            date_precision: "DATE_ONLY".into(),
            merchant: "Fixture shop".into(),
            origin: "MANUAL".into(),
            status: "DRAFT".into(),
            review_status: ReviewStatus::Pending,
            revision: 1,
            created_at: now,
            updated_at: now,
            has_evidence: true,
            source_kinds: ["bank", "card", "email", "order", "receipt"]
                .map(String::from)
                .to_vec(),
            total_yen: 100,
            correction_amount_yen: 0,
            correction_count: 0,
            remaining_refundable_amount_yen: 100,
            items: Vec::new(),
            payments: Vec::new(),
            payer: None,
            recorded_adjustments: Vec::new(),
            effective_settlement: None,
        })
        .unwrap();

        assert!(purchase.has_evidence);
        assert_eq!(
            purchase.source_kinds,
            [
                SourceKind::Bank,
                SourceKind::Card,
                SourceKind::Email,
                SourceKind::Order,
                SourceKind::Receipt,
            ]
        );
    }
}
