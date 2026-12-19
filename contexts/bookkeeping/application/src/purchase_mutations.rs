use async_trait::async_trait;
use bookkeeping_domain::{purchase_payer::PurchasePayer, review::ReviewStatus};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{
    create_and_post_purchase::{
        CreateAndPostPurchaseCommand, CreateAndPostPurchaseResult, CreatedPurchase,
    },
    create_purchase_workflow::CreatePurchaseWorkflowCommand,
    post_purchase_entry::{PostPurchaseEntryCommand, PostPurchaseEntryResult},
    simple_purchase::{CorrectRecordedPurchase, EditPendingPurchase, RecordSimplePurchase},
    workflow_failure::{WorkflowFailure, WorkflowRejection},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatePurchaseRejection {
    InvalidInput,
    Domain(bookkeeping_domain::purchase_commands::CreatePurchaseError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostPurchaseEntryOutput {
    pub household_id: Option<Uuid>,
    pub result: PostPurchaseEntryResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewPurchaseDecision {
    Confirm { confirm_unknown_payment: bool },
    Reject,
    Delete,
    Reopen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewPurchaseCommand {
    pub actor_id: Uuid,
    pub purchase_id: Uuid,
    pub expected_revision: i64,
    pub decision: ReviewPurchaseDecision,
    pub payer: Option<PurchasePayer>,
    pub idempotency_key: String,
    pub request_fingerprint: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchReviewCommand {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub purchases: Vec<ReviewPurchaseCommand>,
    pub expected: Option<BatchReviewImpact>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchReviewImpact {
    pub count: usize,
    pub total_yen: i64,
    pub shared_before_yen: i64,
    pub shared_after_yen: i64,
    pub lines: Vec<BatchReviewLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchReviewLine {
    pub member_id: String,
    pub before_yen: i64,
    pub after_yen: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewPurchaseOutcome {
    pub purchase_id: Uuid,
    pub revision: i64,
    pub status: ReviewStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewPurchaseRejection {
    InvalidInput,
    MissingItems,
    AllocationMismatch,
    PaymentMismatch,
    UnknownPayment,
    ClosedPeriod,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectPurchaseCommand {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub purchase_id: Uuid,
    pub item_id: Option<Uuid>,
    pub amount_delta_yen: Option<i64>,
    pub reason: String,
    pub allocations: Vec<(Uuid, i64)>,
    pub payments: Vec<(Uuid, i64)>,
    pub idempotency_key: String,
    pub request_fingerprint: [u8; 32],
    pub source_document_id: Option<Uuid>,
    pub source_reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedPurchaseDraft {
    pub id: Uuid,
    pub household_id: Uuid,
    pub revision: i64,
    pub payload: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedPurchaseDraftUpdate {
    pub draft: SharedPurchaseDraft,
    pub conflict: bool,
}

#[derive(Debug)]
pub enum SharedPurchaseDraftError {
    BadInput,
    NotFound,
    Infrastructure(String),
}

#[async_trait]
pub trait PurchaseMutationHandler: Send + Sync {
    async fn create_purchase(
        &self,
        command: CreatePurchaseWorkflowCommand,
    ) -> Result<CreatedPurchase, WorkflowFailure<CreatePurchaseRejection, String>>;

    async fn create_and_post_purchase(
        &self,
        command: CreateAndPostPurchaseCommand,
    ) -> Result<CreateAndPostPurchaseResult, WorkflowFailure<WorkflowRejection, String>>;

    async fn record_simple_purchase(
        &self,
        command: RecordSimplePurchase,
    ) -> Result<CreatedPurchase, WorkflowFailure<WorkflowRejection, String>>;

    async fn correct_recorded_purchase(
        &self,
        command: CorrectRecordedPurchase,
    ) -> Result<Uuid, WorkflowFailure<WorkflowRejection, String>>;

    async fn edit_pending_purchase(
        &self,
        command: EditPendingPurchase,
    ) -> Result<CreatedPurchase, WorkflowFailure<WorkflowRejection, String>>;

    async fn post_purchase(
        &self,
        command: PostPurchaseEntryCommand,
    ) -> Result<PostPurchaseEntryOutput, WorkflowFailure<WorkflowRejection, String>>;

    async fn review_purchase(
        &self,
        command: ReviewPurchaseCommand,
    ) -> Result<ReviewPurchaseOutcome, WorkflowFailure<ReviewPurchaseRejection, String>>;

    async fn confirm_purchase_batch(
        &self,
        command: BatchReviewCommand,
    ) -> Result<BatchReviewImpact, WorkflowFailure<ReviewPurchaseRejection, String>>;

    async fn correct_purchase(
        &self,
        command: CorrectPurchaseCommand,
    ) -> Result<(), WorkflowFailure<WorkflowRejection, String>>;

    async fn get_shared_draft(
        &self,
        actor_id: Uuid,
        draft_id: Uuid,
    ) -> Result<SharedPurchaseDraft, SharedPurchaseDraftError>;

    async fn create_shared_draft(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
        payload: String,
    ) -> Result<SharedPurchaseDraft, SharedPurchaseDraftError>;

    async fn update_shared_draft(
        &self,
        actor_id: Uuid,
        draft_id: Uuid,
        expected_revision: i64,
        payload: String,
    ) -> Result<SharedPurchaseDraftUpdate, SharedPurchaseDraftError>;
}
