use async_graphql::{Context, Enum, Error, ID, Interface, Object, Result, Schema as GraphqlSchema};
use uuid::Uuid;

pub mod account_balance_analysis;
pub mod account_balances;
pub mod account_creation;
pub mod account_history;
pub mod account_mutations;
pub mod account_name;
pub mod allocation_rule_query;
mod batch_review;
pub mod card_last4;
pub mod catalog_mutations;
pub mod catalog_queries;
pub mod category;
pub mod financial_mutations;
pub mod funding;
pub mod funding_schedule_query;
pub mod household_lifecycle;
pub mod household_membership;
pub mod household_query;
pub mod ledger_entry;
pub mod ledger_query;
pub mod member_allocation;
pub mod member_pool;
pub mod monthly_spending_query;
pub mod node_batch_catalog_planning;
pub(crate) mod node_financial_batch;
pub mod node_id;
pub(crate) mod node_ledger_entry_batch;
pub(crate) mod node_observation_batch;
pub(crate) mod node_purchase_batch;
mod node_query;
pub mod pagination;
mod payment_identifiers;
pub mod policy_mutations;
pub mod pool_mutations;
pub mod purchase_analytics_query;
pub mod purchase_bulk_mutations;
pub mod purchase_correction_query;
pub mod purchase_corrections_mutations;
pub mod purchase_defaults_query;
pub mod purchase_edit_mutations;
pub mod purchase_mutations;
pub mod purchases_query;
pub mod scalars;
mod settlement_activity;
pub mod settlement_mutations;
pub mod shared_purchase_draft;
pub mod statement_link_mutations;
pub mod statement_refund_correction_query;
pub mod subscriptions;
pub mod unmatched_observations_query;
pub mod viewer_query;
pub use scalars::{DateTime, Long};

pub type Schema = GraphqlSchema<QueryRoot, MutationRoot, subscriptions::SubscriptionRoot>;

#[derive(Clone, Copy, Debug)]
pub struct Actor(pub Uuid);

pub struct Ports {
    pub payment_identifiers: std::sync::Arc<dyn bookkeeping_application::payment_identifiers::PaymentIdentifiers>,
    pub account_balances_query:
        std::sync::Arc<dyn bookkeeping_application::account_balances_query::AccountBalancesQuery>,
    pub create_account:
        std::sync::Arc<dyn bookkeeping_application::create_account::CreateAccountHandler>,
    pub rename_account: std::sync::Arc<dyn bookkeeping_application::account_name::RenameAccountHandler>,
    pub set_card_last4:
        std::sync::Arc<dyn bookkeeping_application::account_card_last4::SetCardLast4Handler>,
    pub financial_mutations: std::sync::Arc<
        dyn cross_context_application::financial_mutations::FinancialMutationsHandler,
    >,
    pub funding_mutation:
        std::sync::Arc<dyn cross_context_application::funding_mutation::FundingMutationHandler>,
    pub settlement_workflow:
        std::sync::Arc<dyn cross_context_application::settlement_workflow::SettlementWorkflow>,
    pub account_financial_mutations: std::sync::Arc<
        dyn cross_context_application::account_financial_mutations::AccountFinancialMutationsHandler,
    >,
    pub subscription_query:
        std::sync::Arc<dyn cross_context_application::subscriptions::SubscriptionQuery>,
    pub unmatched_observations_query: std::sync::Arc<
        dyn cross_context_application::unmatched_observations_query::UnmatchedObservationsQuery,
    >,
    pub purchase_correction_query: std::sync::Arc<
        dyn cross_context_application::purchase_correction_query::PurchaseCorrectionQuery,
    >,
    pub create_pool: std::sync::Arc<dyn policy_application::create_pool::CreatePoolHandler>,
    pub set_pool_funding_rule:
        std::sync::Arc<dyn policy_application::set_pool_funding_rule::SetPoolFundingRuleHandler>,
    pub member_allocation_defaults: std::sync::Arc<dyn household_application::member_allocation::MemberAllocationDefaults>,
    pub set_default_allocation:
        std::sync::Arc<dyn household_application::default_allocation::DefaultAllocationHandler>,
    pub account_balance_analysis_query: std::sync::Arc<
        dyn bookkeeping_application::account_balance_analysis_query::AccountBalanceAnalysisQuery,
    >,
    pub account_history_query:
        std::sync::Arc<dyn bookkeeping_application::account_history_query::AccountHistoryQuery>,
    pub account_node_batch_query: std::sync::Arc<
        dyn bookkeeping_application::account_node_batch_query::AccountNodeBatchQuery,
    >,
    pub monthly_spending_query:
        std::sync::Arc<dyn bookkeeping_application::monthly_spending_query::MonthlySpendingQuery>,
    pub purchase_defaults_query:
        std::sync::Arc<dyn bookkeeping_application::purchase_defaults_query::PurchaseDefaultsQuery>,
    pub purchase_analytics_query: std::sync::Arc<
        dyn bookkeeping_application::purchase_analytics_query::PurchaseAnalyticsQuery,
    >,
    pub purchase_edit_mutations: std::sync::Arc<
        dyn bookkeeping_application::purchase_edit_mutations::PurchaseEditMutationHandler,
    >,
    pub purchase_mutations:
        std::sync::Arc<dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler>,
    pub purchase_search_query:
        std::sync::Arc<dyn bookkeeping_application::purchase_search_query::PurchaseSearchQuery>,
    pub purchase_bulk_mutations: std::sync::Arc<
        dyn cross_context_application::purchase_bulk_mutations::PurchaseBulkMutationHandler,
    >,
    pub statement_link_mutations: std::sync::Arc<
        dyn cross_context_application::statement_link_mutations::StatementLinkMutationsHandler,
    >,
    pub statement_refund_correction_query: std::sync::Arc<
        dyn cross_context_application::statement_refund_correction_query::StatementRefundCorrectionQuery,
    >,
    pub ledger_entry_batch_query: std::sync::Arc<
        dyn bookkeeping_application::ledger_entry_batch_query::LedgerEntryBatchQuery,
    >,
    pub ledger_query:
        std::sync::Arc<dyn cross_context_application::ledger_query::LedgerQueryHandler>,
    pub node_financial_batch_query: std::sync::Arc<
        dyn cross_context_application::node_financial_batch::NodeFinancialBatchQuery,
    >,
    pub purchase_node_batch_query: std::sync::Arc<
        dyn bookkeeping_application::purchase_node_batch_query::PurchaseNodeBatchQuery,
    >,
    pub observation_node_batch_query: std::sync::Arc<
        dyn evidence_application::observation_node_batch_query::ObservationNodeBatchQuery,
    >,
    pub household_query: std::sync::Arc<dyn household_application::household_query::HouseholdQuery>,
    pub create_household: std::sync::Arc<dyn household_application::ports::HouseholdStore>,
    pub household_membership:
        std::sync::Arc<dyn household_application::membership::HouseholdMembershipHandler>,
    pub household_invitation:
        std::sync::Arc<dyn household_application::invitation::HouseholdInvitationHandler>,
    pub household_invitation_node_query: std::sync::Arc<
        dyn household_application::invitation_node_query::HouseholdInvitationNodeQuery,
    >,
    pub policy_node_catalog_planning_query:
        std::sync::Arc<dyn policy_application::node_catalog_planning_query::PolicyNodeBatchQuery>,
    pub budget_mutation: std::sync::Arc<dyn policy_application::budget::BudgetMutationHandler>,
    pub budget_query: std::sync::Arc<dyn policy_application::budget::BudgetQuery>,
    pub recurring_expense_mutation:
        std::sync::Arc<dyn policy_application::recurring_expense::RecurringExpenseMutationHandler>,
    pub recurring_expense_query:
        std::sync::Arc<dyn policy_application::recurring_expense::RecurringExpenseQuery>,
    pub allocation_rules_query:
        std::sync::Arc<dyn policy_application::pool_queries::AllocationRulesQuery>,
    pub funding_schedules_query:
        std::sync::Arc<dyn policy_application::pool_queries::FundingSchedulesQuery>,
    pub set_allocation_rule:
        std::sync::Arc<dyn policy_application::set_allocation_rule::SetAllocationRuleHandler>,
    pub set_funding_schedule:
        std::sync::Arc<dyn policy_application::set_funding_schedule::SetFundingScheduleHandler>,
    pub tag_query: std::sync::Arc<dyn catalog_application::tag_query::TagQuery>,
    pub product_query: std::sync::Arc<dyn catalog_application::product_query::ProductQuery>,
    pub category_mutation: std::sync::Arc<dyn catalog_application::category::CategoryMutation>,
    pub catalog_mutation:
        std::sync::Arc<dyn catalog_application::catalog_mutation::CatalogMutationHandler>,
    pub catalog_node_batch_query:
        std::sync::Arc<dyn catalog_application::node_batch_query::CatalogNodeBatchQuery>,
}

pub(crate) const MAX_PAGE_LIMIT: i32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageLimit(i32);

impl PageLimit {
    pub(crate) fn new(value: Option<i32>, default: i32) -> Result<Self> {
        let limit = value.unwrap_or(default);
        if !(1..=MAX_PAGE_LIMIT).contains(&limit) {
            return Err(Error::new(format!(
                "limit must be between 1 and {MAX_PAGE_LIMIT}"
            )));
        }
        Ok(Self(limit))
    }

    pub(crate) fn as_usize(self) -> usize {
        self.0 as usize
    }
}

pub fn schema(ports: Ports) -> Schema {
    GraphqlSchema::build(QueryRoot, MutationRoot, subscriptions::SubscriptionRoot)
        .limit_depth(12)
        .limit_complexity(500)
        .limit_directives(16)
        .data(ports.payment_identifiers)
        .data(ports.account_balances_query)
        .data(ports.create_account)
        .data(ports.set_card_last4)
        .data(ports.rename_account)
        .data(ports.financial_mutations)
        .data(ports.funding_mutation)
        .data(ports.settlement_workflow)
        .data(ports.account_financial_mutations)
        .data(ports.subscription_query)
        .data(ports.unmatched_observations_query)
        .data(ports.purchase_correction_query)
        .data(ports.create_pool)
        .data(ports.set_pool_funding_rule)
        .data(ports.member_allocation_defaults)
        .data(ports.set_default_allocation)
        .data(ports.account_balance_analysis_query)
        .data(ports.account_history_query)
        .data(ports.account_node_batch_query)
        .data(ports.monthly_spending_query)
        .data(ports.purchase_defaults_query)
        .data(ports.purchase_analytics_query)
        .data(ports.purchase_edit_mutations)
        .data(ports.purchase_mutations)
        .data(ports.purchase_search_query)
        .data(ports.purchase_bulk_mutations)
        .data(ports.statement_link_mutations)
        .data(ports.statement_refund_correction_query)
        .data(ports.ledger_entry_batch_query)
        .data(ports.ledger_query)
        .data(ports.node_financial_batch_query)
        .data(ports.purchase_node_batch_query)
        .data(ports.observation_node_batch_query)
        .data(ports.household_query)
        .data(ports.create_household)
        .data(ports.household_membership)
        .data(ports.household_invitation)
        .data(ports.household_invitation_node_query)
        .data(ports.policy_node_catalog_planning_query)
        .data(ports.budget_mutation)
        .data(ports.budget_query)
        .data(ports.recurring_expense_mutation)
        .data(ports.recurring_expense_query)
        .data(ports.allocation_rules_query)
        .data(ports.funding_schedules_query)
        .data(ports.set_allocation_rule)
        .data(ports.set_funding_schedule)
        .data(ports.tag_query)
        .data(ports.product_query)
        .data(ports.category_mutation)
        .data(ports.catalog_mutation)
        .data(ports.catalog_node_batch_query)
        .data(subscriptions::SubscriptionHub::new())
        .register_output_type::<MutationError>()
        .register_output_type::<ledger_entry::TransferLedgerEntry>()
        .finish()
}

pub struct QueryRoot;

#[Object(name = "Query")]
impl QueryRoot {
    async fn payment_identifiers(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
    ) -> Result<Vec<payment_identifiers::PaymentIdentifierSetting>> {
        payment_identifiers::list(ctx, household_id).await
    }

    async fn node(&self, ctx: &Context<'_>, id: ID) -> Result<Option<ledger_entry::Node>> {
        node_query::graphql_node(ctx, id).await
    }

    async fn nodes(
        &self,
        ctx: &Context<'_>,
        ids: Vec<ID>,
    ) -> Result<Vec<Option<ledger_entry::Node>>> {
        node_query::graphql_nodes(ctx, ids).await
    }

    async fn viewer(&self, ctx: &Context<'_>) -> Result<viewer_query::Viewer> {
        viewer_query::graphql_viewer(ctx).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn tags(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        #[graphql(default = false)] include_archived: bool,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<catalog_queries::TagConnection> {
        catalog_queries::graphql_tags(
            ctx,
            household_id,
            include_archived,
            after,
            before,
            first,
            last,
        )
        .await
    }

    async fn allocation_rules(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<allocation_rule_query::AllocationRuleConnection> {
        allocation_rule_query::graphql_allocation_rules(
            ctx,
            household_id,
            after,
            before,
            first,
            last,
        )
        .await
    }

    async fn product_suggestions(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        query: String,
        merchant: Option<String>,
        #[graphql(default = 8)] first: i32,
    ) -> Result<Vec<catalog_queries::ProductSuggestion>> {
        catalog_queries::graphql_product_suggestions(ctx, household_id, query, merchant, first)
            .await
    }

    async fn product_catalog(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<catalog_queries::ProductConceptConnection> {
        catalog_queries::graphql_product_catalog(ctx, household_id, after, before, first, last)
            .await
    }

    async fn settlement(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        period: policy_mutations::YearMonth,
    ) -> Result<settlement_mutations::Settlement> {
        settlement_mutations::settlement(ctx, household_id, period)
            .await?
            .ok_or_else(|| Error::new("not found"))
    }

    #[allow(clippy::too_many_arguments)]
    async fn settlement_activity(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        first: Option<i32>,
        after: Option<String>,
        kinds: Option<Vec<settlement_activity::SettlementActivityKind>>,
        member_id: Option<ID>,
        #[graphql(default = true)] include_cancelled: bool,
        filter: Option<settlement_activity::SettlementActivityFilter>,
    ) -> Result<settlement_activity::SettlementActivityConnection> {
        settlement_activity::query(
            ctx,
            household_id,
            first,
            after,
            kinds,
            member_id,
            include_cancelled,
            filter,
        )
        .await
    }

    async fn loan_balances(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<settlement_mutations::LoanBalanceConnection> {
        settlement_mutations::loan_balances(ctx, household_id, after, before, first, last).await
    }

    async fn category_parent_edit(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        category_id: ID,
    ) -> Result<Option<category::CategoryParentEdit>> {
        category::category_parent_edit(ctx, household_id, category_id).await
    }

    async fn monthly_category_spending(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
        #[graphql(default)] include_pending: bool,
    ) -> Result<Vec<monthly_spending_query::MonthlyCategorySpending>> {
        monthly_spending_query::graphql_monthly_category_spending(
            ctx,
            household_id,
            from,
            to,
            include_pending,
        )
        .await
    }

    async fn monthly_spending_coverage(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
    ) -> Result<Vec<monthly_spending_query::MonthlySpendingCoverage>> {
        monthly_spending_query::graphql_monthly_spending_coverage(ctx, household_id, from, to).await
    }

    async fn monthly_member_spending(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
    ) -> Result<monthly_spending_query::MonthlyMemberSpendingReport> {
        monthly_spending_query::graphql_monthly_member_spending(ctx, household_id, from, to).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn account_balance_analysis(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        account_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<account_balance_analysis::AccountBalanceAnalysis> {
        account_balance_analysis::resolve_account_balance_analysis(
            ctx,
            household_id,
            account_id,
            from,
            to,
            first,
            after,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn funding_schedules(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        active: Option<bool>,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<funding_schedule_query::FundingScheduleConnection> {
        funding_schedule_query::graphql_funding_schedules(
            ctx,
            household_id,
            active,
            after,
            before,
            first,
            last,
        )
        .await
    }

    async fn account_balances(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
    ) -> Result<Vec<account_balances::AccountBalance>> {
        account_balances::resolve_account_balances(ctx, household_id).await
    }

    async fn account_movements(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<account_history::AccountMovementConnection> {
        account_history::graphql_account_movements(ctx, household_id, after, before, first, last)
            .await
    }

    async fn account_incomes(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<account_history::AccountIncomeConnection> {
        account_history::graphql_account_incomes(ctx, household_id, after, before, first, last)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn budgets(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        period: policy_mutations::YearMonth,
        #[graphql(default = false)] include_archived: bool,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<policy_mutations::BudgetConnection> {
        policy_mutations::graphql_budgets(
            ctx,
            policy_mutations::BudgetQueryParams {
                household_id,
                period,
                include_archived,
                after,
                before,
                first,
                last,
            },
        )
        .await
    }

    async fn budget_periods(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
    ) -> Result<Vec<policy_mutations::BudgetPeriodObject>> {
        policy_mutations::graphql_budget_periods(ctx, household_id, from, to).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn recurring_expenses(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        #[graphql(default = false)] include_archived: bool,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<policy_mutations::RecurringExpenseConnection> {
        policy_mutations::graphql_recurring_expenses(
            ctx,
            household_id,
            include_archived,
            after,
            before,
            first,
            last,
        )
        .await
    }

    async fn member_allocation_history(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
    ) -> Result<Vec<member_allocation::MemberAllocationRevision>> {
        member_allocation::history(ctx, household_id).await
    }

    async fn member_allocation_defaults(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        as_of: policy_mutations::Date,
    ) -> Result<Vec<member_allocation::MemberAllocationEntry>> {
        member_allocation::effective_at(ctx, household_id, as_of).await
    }

    async fn household_invitations(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<household_lifecycle::HouseholdInvitationConnection> {
        household_lifecycle::household_invitations(ctx, household_id, after, before, first, last)
            .await
    }

    async fn households(&self, ctx: &Context<'_>) -> Result<Vec<household_lifecycle::Household>> {
        household_query::graphql_households(ctx).await
    }

    async fn household(
        &self,
        ctx: &Context<'_>,
        id: ID,
    ) -> Result<Option<household_lifecycle::Household>> {
        household_query::graphql_household(ctx, id).await
    }

    async fn purchase_defaults(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
    ) -> Result<Vec<purchase_defaults_query::PurchaseDefault>> {
        purchase_defaults_query::graphql_purchase_defaults(ctx, household_id).await
    }

    async fn purchase_corrections(
        &self,
        ctx: &Context<'_>,
        purchase_id: ID,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<purchase_mutations::PurchaseCorrectionConnection> {
        purchase_correction_query::graphql_purchase_corrections(ctx, purchase_id, first, after)
            .await
    }

    async fn shared_purchase_draft(
        &self,
        ctx: &Context<'_>,
        id: ID,
    ) -> Result<Option<shared_purchase_draft::SharedPurchaseDraft>> {
        shared_purchase_draft::shared_purchase_draft(ctx, id).await
    }

    async fn purchase_analytics(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
    ) -> Result<Vec<purchase_analytics_query::PurchaseAnalyticsEntry>> {
        purchase_analytics_query::graphql_purchase_analytics(ctx, household_id, from, to).await
    }

    async fn purchase_price_observations(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: policy_mutations::YearMonth,
        to: policy_mutations::YearMonth,
        item_ids: Vec<String>,
    ) -> Result<Vec<purchase_analytics_query::PurchasePriceObservation>> {
        purchase_analytics_query::graphql_purchase_price_observations(
            ctx,
            household_id,
            from,
            to,
            item_ids,
        )
        .await
    }

    async fn purchases(
        &self,
        ctx: &Context<'_>,
        filter: purchases_query::PurchaseFilter,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<purchases_query::PurchaseConnection> {
        purchases_query::graphql_purchases(ctx, filter, after, before, first, last).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn ledger(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
        #[graphql(default)] exclude_cancelled_repayments: bool,
    ) -> Result<ledger_query::LedgerConnection> {
        ledger_query::graphql_ledger(
            ctx,
            household_id,
            after,
            before,
            first,
            last,
            exclude_cancelled_repayments,
        )
        .await
    }

    async fn statement_refund_corrections(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        source_document_id: ID,
        source_reference: String,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<statement_refund_correction_query::StatementRefundCorrectionConnection> {
        statement_refund_correction_query::graphql_statement_refund_corrections(
            ctx,
            household_id,
            source_document_id,
            source_reference,
            first,
            after,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn unmatched_observations(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        from: Option<policy_mutations::YearMonth>,
        to: Option<policy_mutations::YearMonth>,
        source_kind: Option<purchase_mutations::SourceKind>,
        state: Option<unmatched_observations_query::UnmatchedObservationState>,
        after: Option<String>,
        before: Option<String>,
        first: Option<i32>,
        last: Option<i32>,
    ) -> Result<unmatched_observations_query::UnmatchedObservationConnection> {
        unmatched_observations_query::graphql_unmatched_observations(
            ctx,
            unmatched_observations_query::UnmatchedObservationsParams {
                household_id,
                from,
                to,
                source_kind,
                state,
                undated_only: false,
                after,
                before,
                first,
                last,
            },
        )
        .await
    }

    async fn undated_unmatched_observations(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        after: Option<String>,
        first: Option<i32>,
    ) -> Result<unmatched_observations_query::UnmatchedObservationConnection> {
        unmatched_observations_query::graphql_undated_unmatched_observations(
            ctx,
            household_id,
            after,
            first,
        )
        .await
    }
}

pub struct MutationRoot;

#[Object]
impl MutationRoot {
    async fn save_payment_identifier(
        &self,
        ctx: &Context<'_>,
        input: payment_identifiers::SavePaymentIdentifierInput,
    ) -> Result<payment_identifiers::PaymentIdentifierSetting> {
        payment_identifiers::save(ctx, input).await
    }

    async fn delete_payment_identifier(
        &self,
        ctx: &Context<'_>,
        household_id: ID,
        id: ID,
    ) -> Result<bool> {
        payment_identifiers::delete(ctx, household_id, id).await
    }

    async fn create_category(
        &self,
        ctx: &Context<'_>,
        input: category::CreateCategoryInput,
    ) -> Result<category::CreateCategoryResult> {
        category::create_category(ctx, input).await
    }

    async fn update_category_name(
        &self,
        ctx: &Context<'_>,
        input: category::UpdateCategoryNameInput,
    ) -> Result<category::UpdateCategoryNameResult> {
        category::update_category_name(ctx, input).await
    }

    async fn update_category_parent(
        &self,
        ctx: &Context<'_>,
        input: category::UpdateCategoryParentInput,
    ) -> Result<category::UpdateCategoryParentResult> {
        category::update_category_parent(ctx, input).await
    }

    async fn set_category_archived(
        &self,
        ctx: &Context<'_>,
        input: category::SetCategoryArchivedInput,
    ) -> Result<category::SetCategoryArchivedResult> {
        category::set_category_archived(ctx, input).await
    }

    async fn record_account_movement(
        &self,
        ctx: &Context<'_>,
        input: account_mutations::RecordAccountMovementInput,
    ) -> Result<account_mutations::RecordAccountMovementResult> {
        account_mutations::graphql_record_account_movement(ctx, input).await
    }

    async fn record_external_income(
        &self,
        ctx: &Context<'_>,
        input: account_mutations::RecordExternalIncomeInput,
    ) -> Result<account_mutations::RecordExternalIncomeResult> {
        account_mutations::graphql_record_external_income(ctx, input).await
    }

    async fn create_account(
        &self,
        ctx: &Context<'_>,
        input: account_creation::CreateAccountInput,
    ) -> Result<account_creation::CreateAccountResult> {
        account_creation::create_account(ctx, input).await
    }

    async fn record_shared_deposit(
        &self,
        ctx: &Context<'_>,
        input: funding::RecordSharedDepositInput,
    ) -> Result<funding::RecordSharedDepositResult> {
        funding::record_shared_deposit(ctx, input).await
    }

    async fn record_funding(
        &self,
        ctx: &Context<'_>,
        input: funding::RecordFundingInput,
    ) -> Result<funding::RecordFundingResult> {
        funding::record_funding(ctx, input).await
    }

    async fn leave_household(
        &self,
        ctx: &Context<'_>,
        input: household_membership::LeaveHouseholdInput,
    ) -> Result<household_membership::LeaveHouseholdResult> {
        household_membership::leave_household(ctx, input).await
    }

    async fn delete_household(
        &self,
        ctx: &Context<'_>,
        input: household_membership::DeleteHouseholdInput,
    ) -> Result<household_membership::DeleteHouseholdResult> {
        household_membership::delete_household(ctx, input).await
    }

    async fn remove_household_member(
        &self,
        ctx: &Context<'_>,
        input: household_membership::RemoveHouseholdMemberInput,
    ) -> Result<household_membership::RemoveHouseholdMemberResult> {
        household_membership::remove_household_member(ctx, input).await
    }

    async fn transfer_household_owner(
        &self,
        ctx: &Context<'_>,
        input: household_membership::TransferHouseholdOwnerInput,
    ) -> Result<household_membership::TransferHouseholdOwnerResult> {
        household_membership::transfer_household_owner(ctx, input).await
    }

    async fn add_household_member(
        &self,
        ctx: &Context<'_>,
        input: household_membership::AddHouseholdMemberInput,
    ) -> Result<household_membership::AddHouseholdMemberResult> {
        household_membership::add_household_member(ctx, input).await
    }
    async fn rename_household_member(
        &self,
        ctx: &Context<'_>,
        input: household_membership::RenameHouseholdMemberInput,
    ) -> Result<household_membership::RenameHouseholdMemberResult> {
        household_membership::rename_household_member(ctx, input).await
    }

    async fn rename_household(
        &self,
        ctx: &Context<'_>,
        input: household_membership::RenameHouseholdInput,
    ) -> Result<household_membership::RenameHouseholdResult> {
        household_membership::rename_household(ctx, input).await
    }

    async fn create_tag(
        &self,
        ctx: &Context<'_>,
        input: catalog_mutations::CreateTagInput,
    ) -> Result<catalog_mutations::CreateTagResult> {
        catalog_mutations::create_tag(ctx, input).await
    }

    async fn update_tag(
        &self,
        ctx: &Context<'_>,
        input: catalog_mutations::UpdateTagInput,
    ) -> Result<catalog_mutations::UpdateTagResult> {
        catalog_mutations::update_tag(ctx, input).await
    }

    async fn archive_tag(
        &self,
        ctx: &Context<'_>,
        input: catalog_mutations::ArchiveTagInput,
    ) -> Result<catalog_mutations::ArchiveTagResult> {
        catalog_mutations::archive_tag(ctx, input).await
    }

    async fn create_product_concept(
        &self,
        ctx: &Context<'_>,
        input: catalog_mutations::CreateProductConceptInput,
    ) -> Result<catalog_mutations::CreateProductConceptResult> {
        catalog_mutations::create_product_concept(ctx, input).await
    }

    async fn create_product_variant(
        &self,
        ctx: &Context<'_>,
        input: catalog_mutations::CreateProductVariantInput,
    ) -> Result<catalog_mutations::CreateProductVariantResult> {
        catalog_mutations::create_product_variant(ctx, input).await
    }

    async fn set_product_alias(
        &self,
        ctx: &Context<'_>,
        input: catalog_mutations::SetProductAliasInput,
    ) -> Result<catalog_mutations::SetProductAliasResult> {
        catalog_mutations::set_product_alias(ctx, input).await
    }

    async fn rename_account(
        &self,
        ctx: &Context<'_>,
        input: account_name::RenameAccountInput,
    ) -> Result<account_name::RenameAccountResult> {
        account_name::rename_account(ctx, input).await
    }

    async fn set_account_card_last4(
        &self,
        ctx: &Context<'_>,
        input: card_last4::SetAccountCardLast4Input,
    ) -> Result<card_last4::SetAccountCardLast4Result> {
        card_last4::set_account_card_last4(ctx, input).await
    }

    async fn create_budget(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::CreateBudgetInput,
    ) -> Result<policy_mutations::CreateBudgetResult> {
        policy_mutations::create_budget(ctx, input).await
    }

    async fn update_budget(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::UpdateBudgetInput,
    ) -> Result<policy_mutations::UpdateBudgetResult> {
        policy_mutations::update_budget(ctx, input).await
    }

    async fn archive_budget(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::ArchiveBudgetInput,
    ) -> Result<policy_mutations::ArchiveBudgetResult> {
        policy_mutations::archive_budget(ctx, input).await
    }

    async fn create_recurring_expense(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::CreateRecurringExpenseInput,
    ) -> Result<policy_mutations::CreateRecurringExpenseResult> {
        policy_mutations::create_recurring_expense(ctx, input).await
    }

    async fn update_recurring_expense(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::UpdateRecurringExpenseInput,
    ) -> Result<policy_mutations::UpdateRecurringExpenseResult> {
        policy_mutations::update_recurring_expense(ctx, input).await
    }

    async fn archive_recurring_expense(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::ArchiveRecurringExpenseInput,
    ) -> Result<policy_mutations::ArchiveRecurringExpenseResult> {
        policy_mutations::archive_recurring_expense(ctx, input).await
    }

    async fn match_recurring_expense(
        &self,
        ctx: &Context<'_>,
        input: policy_mutations::MatchRecurringExpenseInput,
    ) -> Result<policy_mutations::MatchRecurringExpenseResult> {
        policy_mutations::match_recurring_expense(ctx, input).await
    }

    async fn create_household(
        &self,
        ctx: &Context<'_>,
        input: household_lifecycle::CreateHouseholdInput,
    ) -> Result<household_lifecycle::CreateHouseholdResult> {
        household_lifecycle::create_household(ctx, input).await
    }

    async fn create_household_invitation(
        &self,
        ctx: &Context<'_>,
        input: household_lifecycle::CreateHouseholdInvitationInput,
    ) -> Result<household_lifecycle::CreateHouseholdInvitationResult> {
        household_lifecycle::create_household_invitation(ctx, input).await
    }

    async fn accept_household_invitation(
        &self,
        ctx: &Context<'_>,
        input: household_lifecycle::AcceptHouseholdInvitationInput,
    ) -> Result<household_lifecycle::AcceptHouseholdInvitationResult> {
        household_lifecycle::accept_household_invitation(ctx, input).await
    }

    async fn revoke_household_invitation(
        &self,
        ctx: &Context<'_>,
        input: household_lifecycle::RevokeHouseholdInvitationInput,
    ) -> Result<household_lifecycle::RevokeHouseholdInvitationResult> {
        household_lifecycle::revoke_household_invitation(ctx, input).await
    }

    async fn record_transfer(
        &self,
        ctx: &Context<'_>,
        input: financial_mutations::RecordTransferInput,
    ) -> Result<financial_mutations::RecordTransferResult> {
        financial_mutations::record_transfer(ctx, input).await
    }

    async fn record_repayment(
        &self,
        ctx: &Context<'_>,
        input: financial_mutations::RecordRepaymentInput,
    ) -> Result<financial_mutations::RecordRepaymentResult> {
        financial_mutations::record_repayment(ctx, input).await
    }

    async fn create_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_mutations::CreatePurchaseInput,
    ) -> Result<purchase_mutations::CreatePurchaseResult> {
        purchase_mutations::create_purchase(ctx, input).await
    }

    async fn correct_recorded_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_mutations::CorrectRecordedPurchaseInput,
    ) -> Result<purchase_mutations::CreatePurchaseResult> {
        purchase_mutations::correct_recorded_purchase(ctx, input).await
    }

    async fn edit_pending_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_mutations::EditPendingPurchaseInput,
    ) -> Result<purchase_mutations::CreatePurchaseResult> {
        purchase_mutations::edit_pending_purchase(ctx, input).await
    }

    async fn create_and_post_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_mutations::CreatePurchaseInput,
    ) -> Result<purchase_mutations::CreateAndPostPurchaseResult> {
        purchase_mutations::create_and_post_purchase(ctx, input).await
    }

    async fn post_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_mutations::PostPurchaseInput,
    ) -> Result<purchase_mutations::PostPurchaseResult> {
        purchase_mutations::post_purchase(ctx, input).await
    }

    async fn confirm_purchase_batch(
        &self,
        ctx: &Context<'_>,
        input: batch_review::BatchReviewInput,
    ) -> Result<batch_review::BatchReviewResult> {
        batch_review::confirm_batch(ctx, input).await
    }

    async fn review_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_mutations::ReviewPurchaseInput,
    ) -> Result<purchase_mutations::ReviewPurchaseResult> {
        purchase_mutations::review_purchase(ctx, input).await
    }

    async fn update_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_edit_mutations::UpdatePurchaseInput,
    ) -> Result<purchase_edit_mutations::UpdatePurchaseResult> {
        purchase_edit_mutations::update_purchase(ctx, input).await
    }

    async fn update_purchase_item(
        &self,
        ctx: &Context<'_>,
        input: purchase_edit_mutations::UpdatePurchaseItemInput,
    ) -> Result<purchase_edit_mutations::UpdatePurchaseItemResult> {
        purchase_edit_mutations::update_purchase_item(ctx, input).await
    }

    async fn bulk_update_purchase_items(
        &self,
        ctx: &Context<'_>,
        input: purchase_edit_mutations::BulkUpdatePurchaseItemsInput,
    ) -> Result<purchase_edit_mutations::BulkUpdatePurchaseItemsResult> {
        purchase_edit_mutations::bulk_update_purchase_items(ctx, input).await
    }

    async fn bulk_delete_purchase_items(
        &self,
        ctx: &Context<'_>,
        input: purchase_edit_mutations::BulkDeletePurchaseItemsInput,
    ) -> Result<purchase_edit_mutations::BulkDeletePurchaseItemsResult> {
        purchase_edit_mutations::bulk_delete_purchase_items(ctx, input).await
    }

    async fn create_pool(
        &self,
        ctx: &Context<'_>,
        input: pool_mutations::CreatePoolInput,
    ) -> Result<pool_mutations::CreatePoolResult> {
        pool_mutations::create_pool(ctx, input).await
    }

    async fn set_pool_funding_rule(
        &self,
        ctx: &Context<'_>,
        input: pool_mutations::SetPoolFundingRuleInput,
    ) -> Result<pool_mutations::SetPoolFundingRuleResult> {
        pool_mutations::set_pool_funding_rule(ctx, input).await
    }

    async fn set_member_allocation_defaults(
        &self,
        ctx: &Context<'_>,
        input: member_allocation::SetMemberAllocationDefaultsInput,
    ) -> Result<member_allocation::SetMemberAllocationDefaultsResult> {
        member_allocation::set(ctx, input).await
    }

    async fn set_default_allocation(
        &self,
        ctx: &Context<'_>,
        input: pool_mutations::SetDefaultAllocationInput,
    ) -> Result<pool_mutations::SetDefaultAllocationResult> {
        pool_mutations::set_default_allocation(ctx, input).await
    }

    async fn set_allocation_rule(
        &self,
        ctx: &Context<'_>,
        input: pool_mutations::SetAllocationRuleInput,
    ) -> Result<pool_mutations::SetAllocationRuleResult> {
        pool_mutations::set_allocation_rule(ctx, input).await
    }

    async fn set_funding_schedule(
        &self,
        ctx: &Context<'_>,
        input: pool_mutations::SetFundingScheduleInput,
    ) -> Result<pool_mutations::SetFundingScheduleResult> {
        pool_mutations::set_funding_schedule(ctx, input).await
    }

    async fn close_period(
        &self,
        ctx: &Context<'_>,
        input: settlement_mutations::ClosePeriodInput,
    ) -> Result<settlement_mutations::ClosePeriodResult> {
        settlement_mutations::close_period(ctx, input)
    }

    async fn create_shared_purchase_draft(
        &self,
        ctx: &Context<'_>,
        input: shared_purchase_draft::CreateSharedPurchaseDraftInput,
    ) -> Result<shared_purchase_draft::CreateSharedPurchaseDraftResult> {
        shared_purchase_draft::create_shared_purchase_draft(ctx, input).await
    }

    async fn update_shared_purchase_draft(
        &self,
        ctx: &Context<'_>,
        input: shared_purchase_draft::UpdateSharedPurchaseDraftInput,
    ) -> Result<shared_purchase_draft::UpdateSharedPurchaseDraftResult> {
        shared_purchase_draft::update_shared_purchase_draft(ctx, input).await
    }

    async fn bulk_update_purchases(
        &self,
        ctx: &Context<'_>,
        input: purchase_bulk_mutations::BulkUpdatePurchasesInput,
    ) -> Result<purchase_bulk_mutations::BulkUpdatePurchasesResult> {
        purchase_bulk_mutations::bulk_update_purchases(ctx, input).await
    }

    async fn save_purchase_item_edits(
        &self,
        ctx: &Context<'_>,
        input: purchase_bulk_mutations::SavePurchaseItemEditsInput,
    ) -> Result<purchase_bulk_mutations::SavePurchaseItemEditsResult> {
        purchase_bulk_mutations::save_purchase_item_edits(ctx, input).await
    }

    async fn link_statement_account_movement(
        &self,
        ctx: &Context<'_>,
        input: statement_link_mutations::LinkStatementAccountMovementInput,
    ) -> Result<statement_link_mutations::LinkStatementAccountMovementResult> {
        statement_link_mutations::link_statement_account_movement(ctx, input).await
    }

    async fn link_statement_account_income(
        &self,
        ctx: &Context<'_>,
        input: statement_link_mutations::LinkStatementAccountIncomeInput,
    ) -> Result<statement_link_mutations::LinkStatementAccountIncomeResult> {
        statement_link_mutations::link_statement_account_income(ctx, input).await
    }

    async fn link_statement_transfer(
        &self,
        ctx: &Context<'_>,
        input: statement_link_mutations::LinkStatementTransferInput,
    ) -> Result<statement_link_mutations::LinkStatementTransferResult> {
        statement_link_mutations::link_statement_transfer(ctx, input).await
    }

    async fn link_statement_refund_correction(
        &self,
        ctx: &Context<'_>,
        input: statement_link_mutations::LinkStatementRefundCorrectionInput,
    ) -> Result<statement_link_mutations::LinkStatementRefundCorrectionResult> {
        statement_link_mutations::link_statement_refund_correction(ctx, input).await
    }

    async fn correct_purchase(
        &self,
        ctx: &Context<'_>,
        input: purchase_corrections_mutations::CorrectPurchaseInput,
    ) -> Result<purchase_corrections_mutations::CorrectPurchaseResult> {
        purchase_corrections_mutations::correct_purchase(ctx, input).await
    }

    async fn correct_purchase_from_statement(
        &self,
        ctx: &Context<'_>,
        input: purchase_corrections_mutations::CorrectPurchaseFromStatementInput,
    ) -> Result<purchase_corrections_mutations::CorrectPurchaseResult> {
        purchase_corrections_mutations::correct_purchase_from_statement(ctx, input).await
    }
}

pub(crate) fn actor(ctx: &Context<'_>) -> Result<Actor> {
    ctx.data::<Actor>()
        .copied()
        .map_err(|_| Error::new("authentication required"))
}

pub fn encode_household_id(id: Uuid) -> ID {
    node_query::encode_global_node_id("Household", id)
}

pub fn decode_household_id(id: &ID) -> Result<Uuid> {
    node_id::decode(id.as_str(), node_id::NodeKind::Household)
        .map_err(|_| Error::new("invalid Household node ID"))
}

pub(crate) fn internal_error(error: impl std::fmt::Debug) -> Error {
    tracing::error!(error = ?error, "GraphQL operation failed");
    Error::new("internal server error")
}

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum MutationErrorCode {
    BadInput,
    Conflict,
    NotFound,
}

#[derive(Interface)]
#[graphql(
    field(name = "code", ty = "&MutationErrorCode"),
    field(name = "message", ty = "&String")
)]
pub enum MutationError {
    CreateCategoryUserError(category::CreateCategoryUserError),
    UpdateCategoryNameUserError(category::UpdateCategoryNameUserError),
    SetCategoryArchivedUserError(category::SetCategoryArchivedUserError),
    UpdateCategoryParentUserError(category::UpdateCategoryParentUserError),
    RecordAccountMovementUserError(account_mutations::RecordAccountMovementUserError),
    RecordExternalIncomeUserError(account_mutations::RecordExternalIncomeUserError),
    CreateAccountUserError(account_creation::CreateAccountUserError),
    RecordFundingUserError(funding::RecordFundingUserError),
    LeaveHouseholdUserError(household_membership::LeaveHouseholdUserError),
    DeleteHouseholdUserError(household_membership::DeleteHouseholdUserError),
    RemoveHouseholdMemberUserError(household_membership::RemoveHouseholdMemberUserError),
    TransferHouseholdOwnerUserError(household_membership::TransferHouseholdOwnerUserError),
    AddHouseholdMemberUserError(household_membership::AddHouseholdMemberUserError),
    RenameHouseholdUserError(household_membership::RenameHouseholdUserError),
    CreateTagUserError(catalog_mutations::CreateTagUserError),
    UpdateTagUserError(catalog_mutations::UpdateTagUserError),
    ArchiveTagUserError(catalog_mutations::ArchiveTagUserError),
    CreateProductConceptUserError(catalog_mutations::CreateProductConceptUserError),
    CreateProductVariantUserError(catalog_mutations::CreateProductVariantUserError),
    SetProductAliasUserError(catalog_mutations::SetProductAliasUserError),
    SetAccountCardLast4UserError(card_last4::SetAccountCardLast4UserError),
    RenameAccountUserError(account_name::RenameAccountUserError),
    CreateBudgetUserError(policy_mutations::CreateBudgetUserError),
    UpdateBudgetUserError(policy_mutations::UpdateBudgetUserError),
    ArchiveBudgetUserError(policy_mutations::ArchiveBudgetUserError),
    CreateRecurringExpenseUserError(policy_mutations::CreateRecurringExpenseUserError),
    UpdateRecurringExpenseUserError(policy_mutations::UpdateRecurringExpenseUserError),
    ArchiveRecurringExpenseUserError(policy_mutations::ArchiveRecurringExpenseUserError),
    MatchRecurringExpenseUserError(policy_mutations::MatchRecurringExpenseUserError),
    CreateHouseholdUserError(household_lifecycle::CreateHouseholdUserError),
    CreateHouseholdInvitationUserError(household_lifecycle::CreateHouseholdInvitationUserError),
    AcceptHouseholdInvitationUserError(household_lifecycle::AcceptHouseholdInvitationUserError),
    RevokeHouseholdInvitationUserError(household_lifecycle::RevokeHouseholdInvitationUserError),
    RecordTransferUserError(financial_mutations::RecordTransferUserError),
    RecordRepaymentUserError(financial_mutations::RecordRepaymentUserError),
    CreatePurchaseUserError(purchase_mutations::CreatePurchaseUserError),
    CreateAndPostPurchaseUserError(purchase_mutations::CreateAndPostPurchaseUserError),
    PostPurchaseUserError(purchase_mutations::PostPurchaseUserError),
    ReviewPurchaseUserError(purchase_mutations::ReviewPurchaseUserError),
    UpdatePurchaseUserError(purchase_edit_mutations::UpdatePurchaseUserError),
    UpdatePurchaseItemUserError(purchase_edit_mutations::UpdatePurchaseItemUserError),
    BulkUpdatePurchaseItemsUserError(purchase_edit_mutations::BulkUpdatePurchaseItemsUserError),
    BulkDeletePurchaseItemsUserError(purchase_edit_mutations::BulkDeletePurchaseItemsUserError),
    CreatePoolUserError(pool_mutations::CreatePoolUserError),
    SetPoolFundingRuleUserError(pool_mutations::SetPoolFundingRuleUserError),
    SetMemberAllocationDefaultsUserError(member_allocation::SetMemberAllocationDefaultsUserError),
    SetDefaultAllocationUserError(pool_mutations::SetDefaultAllocationUserError),
    SetAllocationRuleUserError(pool_mutations::SetAllocationRuleUserError),
    SetFundingScheduleUserError(pool_mutations::SetFundingScheduleUserError),
    ClosePeriodUserError(settlement_mutations::ClosePeriodUserError),
    CorrectPurchaseUserError(purchase_corrections_mutations::CorrectPurchaseUserError),
    LinkStatementAccountMovementUserError(
        statement_link_mutations::LinkStatementAccountMovementUserError,
    ),
    LinkStatementAccountIncomeUserError(
        statement_link_mutations::LinkStatementAccountIncomeUserError,
    ),
    LinkStatementTransferUserError(statement_link_mutations::LinkStatementTransferUserError),
    LinkStatementRefundCorrectionUserError(
        statement_link_mutations::LinkStatementRefundCorrectionUserError,
    ),
    SharedPurchaseDraftUserError(shared_purchase_draft::SharedPurchaseDraftUserError),
    UpdateSharedPurchaseDraftConflict(shared_purchase_draft::UpdateSharedPurchaseDraftConflict),
    BulkUpdatePurchasesUserError(purchase_bulk_mutations::BulkUpdatePurchasesUserError),
    SavePurchaseItemEditsUserError(purchase_bulk_mutations::SavePurchaseItemEditsUserError),
}

#[cfg(test)]
mod tests {
    use super::PageLimit;

    #[tokio::test]
    async fn delete_household_error_supports_concrete_and_interface_fragments() {
        let schema = async_graphql::Schema::build(
            super::QueryRoot,
            super::MutationRoot,
            super::subscriptions::SubscriptionRoot,
        )
        .register_output_type::<super::MutationError>()
        .finish();
        let response = schema
            .execute(
                async_graphql::Request::new(
                    r#"mutation {
                        deleteHousehold(input: { householdId: "not-a-household-id" }) {
                            __typename
                            ... on DeleteHouseholdSuccess { householdId }
                            ... on MutationError { legacyCode: code legacyMessage: message }
                            ... on DeleteHouseholdUserError { code message }
                        }
                    }"#,
                )
                .data(super::Actor(uuid::Uuid::nil())),
            )
            .await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        let data = response.data.into_json().unwrap();
        let error = &data["deleteHousehold"];
        assert_eq!(error["__typename"], "DeleteHouseholdUserError");
        assert_eq!(error["code"], "BAD_INPUT");
        assert_eq!(error["legacyCode"], error["code"]);
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
        assert_eq!(error["legacyMessage"], error["message"]);
    }

    #[test]
    fn page_limit_rejects_out_of_bounds_values() {
        assert!(PageLimit::new(Some(0), 20).is_err());
        assert!(PageLimit::new(Some(-1), 20).is_err());
        assert!(PageLimit::new(Some(101), 20).is_err());
        assert_eq!(PageLimit::new(None, 20).unwrap().as_usize(), 20);
        assert_eq!(PageLimit::new(Some(1), 20).unwrap().as_usize(), 1);
        assert_eq!(PageLimit::new(Some(100), 20).unwrap().as_usize(), 100);
    }
}
