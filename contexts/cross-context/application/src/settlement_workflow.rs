use async_trait::async_trait;
use bookkeeping_application::settlement_query::{GetSettlementQuery, SettlementQueryResult};
use bookkeeping_domain::close_period::ClosePeriodError;
use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseSettlementCommand {
    pub household_id: Uuid,
    pub actor_id: Uuid,
    pub period: String,
    pub expected_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoanBalanceProjection {
    pub id: Uuid,
    pub lender_member_id: Uuid,
    pub borrower_member_id: Uuid,
    pub principal_yen: i64,
    pub repaid_yen: i64,
    pub balance_yen: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettlementQueryFailure {
    NotFound,
    Infrastructure(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    SharedDeposit,
    SettlementTransfer,
    Gift,
    Loan,
    Repayment,
}

impl ActivityKind {
    pub fn from_key(key: &str) -> Option<Self> {
        [
            Self::SharedDeposit,
            Self::SettlementTransfer,
            Self::Gift,
            Self::Loan,
            Self::Repayment,
        ]
        .into_iter()
        .find(|kind| kind.key() == key)
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::SharedDeposit => "SHARED_DEPOSIT",
            Self::SettlementTransfer => "SETTLEMENT_TRANSFER",
            Self::Gift => "GIFT",
            Self::Loan => "LOAN",
            Self::Repayment => "REPAYMENT",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivitySource {
    Deposit,
    LegacyFunding,
    Transfer,
}

impl ActivitySource {
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Deposit, Self::LegacyFunding, Self::Transfer]
            .into_iter()
            .find(|source| source.key() == key)
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Deposit => "deposit",
            Self::LegacyFunding => "legacy_funding",
            Self::Transfer => "transfer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityPosition {
    pub occurred_at: DateTime<Utc>,
    pub id: Uuid,
    pub source: ActivitySource,
}

#[derive(Default)]
pub struct SettlementActivityFilters {
    pub cancelled: Option<bool>,
    pub from_member_id: Option<Uuid>,
    pub to_member_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub before: Option<DateTime<Utc>>,
    pub amount_yen: Option<i64>,
}

pub struct SettlementActivityQuery {
    pub actor_id: Uuid,
    pub household_id: Uuid,
    pub kinds: Vec<ActivityKind>,
    pub member_id: Option<Uuid>,
    pub include_cancelled: bool,
    pub filters: SettlementActivityFilters,
    pub after: Option<ActivityPosition>,
    pub first: u16,
}

#[derive(Debug)]
pub struct SettlementActivityRow {
    pub position: ActivityPosition,
    pub kind: ActivityKind,
    pub amount_yen: i64,
    pub from_member_id: Uuid,
    pub from_member_name: String,
    pub to_member_id: Option<Uuid>,
    pub to_member_name: Option<String>,
    pub description: Option<String>,
    pub cancelled: bool,
    pub revision: i64,
    pub editable: bool,
    pub affects_settlement: bool,
}

#[derive(Debug)]
pub struct SettlementActivityPage {
    pub rows: Vec<SettlementActivityRow>,
    pub has_next_page: bool,
}

#[derive(Debug)]
pub enum SettlementActivityFailure {
    NotFound,
    InvalidInput,
    Infrastructure(String),
}

#[async_trait]
pub trait SettlementWorkflow: Send + Sync {
    async fn close(
        &self,
        command: CloseSettlementCommand,
    ) -> Result<
        SettlementQueryResult,
        bookkeeping_application::workflow_failure::WorkflowFailure<ClosePeriodError, String>,
    >;

    async fn get(
        &self,
        actor_id: Uuid,
        query: GetSettlementQuery,
    ) -> Result<SettlementQueryResult, SettlementQueryFailure>;

    async fn get_many(
        &self,
        queries: Vec<GetSettlementQuery>,
    ) -> Result<Vec<SettlementQueryResult>, String>;

    async fn activity(
        &self,
        query: SettlementActivityQuery,
    ) -> Result<SettlementActivityPage, SettlementActivityFailure>;

    async fn loan_balances(
        &self,
        actor_id: Uuid,
        household_id: Uuid,
    ) -> Result<Vec<LoanBalanceProjection>, SettlementQueryFailure>;
}
