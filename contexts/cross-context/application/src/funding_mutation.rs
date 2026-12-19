use async_trait::async_trait;
use bookkeeping_application::{
    funding_record::RecordFundingWorkflowCommand, workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::funding_record::RecordFundingError;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FundingMutationResult {
    pub ledger_entry_id: Uuid,
    pub projection: crate::ledger_query::FundingLedgerEntryProjection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSharedDeposit {
    pub household_id: Uuid,
    pub member_id: Uuid,
    pub actor_id: Uuid,
    pub amount_yen: i64,
    pub occurred_at: chrono::DateTime<chrono::Utc>,
    pub description: Option<String>,
    pub idempotency_key: String,
}

#[async_trait]
pub trait FundingMutationHandler: Send + Sync {
    async fn record_shared_deposit(
        &self,
        command: RecordSharedDeposit,
    ) -> Result<Uuid, WorkflowFailure<RecordFundingError, String>>;

    async fn record_funding(
        &self,
        command: RecordFundingWorkflowCommand,
    ) -> Result<FundingMutationResult, WorkflowFailure<RecordFundingError, String>>;
}
