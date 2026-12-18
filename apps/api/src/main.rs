use std::{env, error::Error, net::SocketAddr, sync::Arc, time::Duration};

use axum::middleware;
use horse_auth::{AuthConfig, AuthService};
use horse_graphql_api::schema;
use horse_http_api::{Config, McpGatewayConfig, mcp_gateway_router, router};
use horse_object_storage::ObjectStore;
use horse_observability::Telemetry;
use horse_postgres_common::connect;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

mod telemetry;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let telemetry = Telemetry::init("horse-api", filter)?;

    let database_url = env::var("DATABASE_URL")?;
    let port = env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8080);
    let pool = connect(database_url).await?;
    let public_origin = env::var("PUBLIC_ORIGIN").unwrap_or_default();
    let frontend_origin = env::var("FRONTEND_ORIGIN").unwrap_or_default();
    let gateway = configured_mcp_gateway(port, &public_origin)?;
    let oidc_issuer = env::var("OIDC_ISSUER_URL").unwrap_or_default();
    let auth = AuthService::new(
        pool.clone(),
        AuthConfig {
            issuer_url: oidc_issuer.clone(),
            client_id: env::var("OIDC_CLIENT_ID").unwrap_or_default(),
            client_secret: env::var("OIDC_CLIENT_SECRET").unwrap_or_default(),
            redirect_url: env::var("OIDC_REDIRECT_URL").unwrap_or_default(),
            public_origin: public_origin.clone(),
            frontend_origin: frontend_origin.clone(),
        },
    )
    .await?;
    if gateway.is_some() && auth.is_none() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "MCP requires configured Web login",
        )
        .into());
    }
    let graphql_schema = schema(
        horse_graphql_api::Ports {
            account_history_query: Arc::new(
                bookkeeping_postgres::account_history_query::PostgresAccountHistoryQuery::new(
                    pool.clone(),
                ),
            ),
            account_node_batch_query: Arc::new(
                bookkeeping_postgres::account_node_batch_query::PostgresAccountNodeBatchQuery::new(
                    pool.clone(),
                ),
            ),
            account_balances_query: Arc::new(
                bookkeeping_postgres::account_balances::PostgresAccountBalancesQuery::new(
                    pool.clone(),
                ),
            ),
            create_account: Arc::new(
                bookkeeping_postgres::create_account::PostgresCreateAccountHandler::new(
                    pool.clone(),
                ),
            ),
            rename_account: Arc::new(
                bookkeeping_postgres::account_name::PostgresRenameAccountHandler::new(pool.clone()),
            ),
            set_card_last4: Arc::new(
                bookkeeping_postgres::account_card_last4::PostgresSetCardLast4Handler::new(
                    pool.clone(),
                ),
            ),
            financial_mutations: Arc::new(
                cross_context_postgres::financial_mutations::PostgresFinancialMutations::new(
                    pool.clone(),
                ),
            ),
            funding_mutation: Arc::new(
                cross_context_postgres::funding_mutation::PostgresFundingMutationHandler::new(
                    pool.clone(),
                ),
            ),
            settlement_workflow: Arc::new(
                cross_context_postgres::settlement_workflow::PostgresSettlementWorkflow::new(
                    pool.clone(),
                ),
            ),
            account_financial_mutations: Arc::new(
                cross_context_postgres::account_financial_mutations::PostgresAccountFinancialMutations::new(
                    pool.clone(),
                ),
            ),
            subscription_query: Arc::new(
                cross_context_postgres::subscriptions::PostgresSubscriptionQuery::new(
                    pool.clone(),
                ),
            ),
            home_summary_query: Arc::new(
                cross_context_postgres::home_summary_query::PostgresHomeSummaryQuery::new(
                    pool.clone(),
                ),
            ),
            unmatched_observations_query: Arc::new(
                cross_context_postgres::unmatched_observations_query_port::PostgresUnmatchedObservationsQuery::new(
                    pool.clone(),
                ),
            ),
            purchase_correction_query: Arc::new(
                cross_context_postgres::purchase_correction_query::PostgresPurchaseCorrectionQuery::new(
                    pool.clone(),
                ),
            ),
            create_pool: Arc::new(
                policy_postgres::pool_mutations::PostgresCreatePoolHandler::new(pool.clone()),
            ),
            set_pool_funding_rule: Arc::new(
                policy_postgres::set_pool_funding_rule::PostgresSetPoolFundingRuleHandler::new(
                    pool.clone(),
                ),
            ),
            set_default_allocation: Arc::new(
                household_postgres::set_default_allocation::PostgresDefaultAllocationHandler::new(
                    pool.clone(),
                ),
            ),
            account_balance_analysis_query: Arc::new(
                bookkeeping_postgres::account_balance_analysis::PostgresAccountBalanceAnalysisQuery::new(
                    pool.clone(),
                ),
            ),
            ledger_entry_batch_query: Arc::new(
                bookkeeping_postgres::ledger_entry_batch_query::PostgresLedgerEntryBatchQuery::new(
                    pool.clone(),
                ),
            ),
            ledger_query: Arc::new(
                cross_context_postgres::ledger_query_port::PostgresLedgerQueryHandler::new(
                    pool.clone(),
                ),
            ),
            node_financial_batch_query: Arc::new(
                cross_context_postgres::node_financial_batch::PostgresNodeFinancialBatchQuery::new(
                    pool.clone(),
                ),
            ),
            purchase_node_batch_query: Arc::new(
                bookkeeping_postgres::purchase_node_batch_query::PostgresPurchaseNodeBatchQuery::new(
                    pool.clone(),
                ),
            ),
            observation_node_batch_query: Arc::new(
                evidence_postgres::observation_node_batch_query::PostgresObservationNodeBatchQuery::new(
                    pool.clone(),
                ),
            ),
            household_query: Arc::new(
                household_postgres::household_query::PostgresHouseholdQuery::new(pool.clone()),
            ),
            create_household: Arc::new(household_postgres::create_household::PostgresHouseholds::new(pool.clone())),
            household_membership: Arc::new(
                household_postgres::household_membership::PostgresHouseholdMembership::new(
                    pool.clone(),
                ),
            ),
            household_invitation: Arc::new(
                household_postgres::household_invitation::PostgresHouseholdInvitationHandler::new(
                    pool.clone(),
                ),
            ),
            household_invitation_node_query: Arc::new(
                household_postgres::invitation_node_query::PostgresHouseholdInvitationNodeQuery::new(
                    pool.clone(),
                ),
            ),
            policy_node_catalog_planning_query: Arc::new(
                policy_postgres::node_catalog_planning_query::PostgresPolicyNodeBatchQuery::new(
                    pool.clone(),
                ),
            ),
            budget_mutation: Arc::new(
                policy_postgres::policy_mutations::PostgresBudgetMutationHandler::new(
                    pool.clone(),
                ),
            ),
            budget_query: Arc::new(
                policy_postgres::policy_mutations::PostgresBudgetMutationHandler::new(
                    pool.clone(),
                ),
            ),
            recurring_expense_mutation: Arc::new(
                policy_postgres::policy_mutations::PostgresRecurringExpenseMutationHandler::new(
                    pool.clone(),
                ),
            ),
            recurring_expense_query: Arc::new(
                policy_postgres::policy_mutations::PostgresRecurringExpenseMutationHandler::new(
                    pool.clone(),
                ),
            ),
            allocation_rules_query: Arc::new(
                policy_postgres::pool_queries::PostgresAllocationRulesQuery::new(pool.clone()),
            ),
            funding_schedules_query: Arc::new(
                policy_postgres::pool_queries::PostgresFundingSchedulesQuery::new(pool.clone()),
            ),
            monthly_spending_query: Arc::new(
                bookkeeping_postgres::monthly_spending_query::PostgresMonthlySpendingQuery::new(
                    pool.clone(),
                ),
            ),
            purchase_defaults_query: Arc::new(
                bookkeeping_postgres::purchase_defaults_query::PostgresPurchaseDefaultsQuery::new(
                    pool.clone(),
                ),
            ),
            purchase_analytics_query: Arc::new(
                bookkeeping_postgres::purchase_analytics_query::PostgresPurchaseAnalyticsQuery::new(
                    pool.clone(),
                ),
            ),
            purchase_edit_mutations: Arc::new(
                cross_context_postgres::purchase_edit_mutations::PostgresPurchaseEditMutationHandler::new(
                    pool.clone(),
                ),
            ),
            purchase_mutations: Arc::new(
                cross_context_postgres::purchase_mutations::PostgresPurchaseMutationHandler::new(
                    pool.clone(),
                ),
            ),
            purchase_search_query: Arc::new(
                cross_context_postgres::purchase_search_query::PostgresPurchaseSearchQuery::new(
                    pool.clone(),
                ),
            ),
            purchase_bulk_mutations: Arc::new(
                cross_context_postgres::purchase_bulk_mutations::PostgresPurchaseBulkMutationHandler::new(
                    pool.clone(),
                ),
            ),
            statement_link_mutations: Arc::new(
                cross_context_postgres::statement_link_mutations::PostgresStatementLinkMutations::new(
                    pool.clone(),
                ),
            ),
            statement_refund_correction_query: Arc::new(
                cross_context_postgres::statement_refund_correction_query::PostgresStatementRefundCorrectionQuery::new(
                    pool.clone(),
                ),
            ),
            set_allocation_rule: Arc::new(
                policy_postgres::set_allocation_rule::PostgresSetAllocationRuleHandler::new(
                    pool.clone(),
                ),
            ),
            set_funding_schedule: Arc::new(
                policy_postgres::set_funding_schedule::PostgresSetFundingScheduleHandler::new(
                    pool.clone(),
                ),
            ),
            tag_query: Arc::new(catalog_postgres::tag_query::PostgresTagQuery::new(
                pool.clone(),
            )),
            product_query: Arc::new(catalog_postgres::product_query::PostgresProductQuery::new(
                pool.clone(),
            )),
            category_mutation: Arc::new(
                catalog_postgres::category_mutation::PostgresCategoryMutation::new(pool.clone()),
            ),
            catalog_mutation: Arc::new(
                catalog_postgres::catalog_mutation::PostgresCatalogMutation::new(pool.clone()),
            ),
            catalog_node_batch_query: Arc::new(
                catalog_postgres::node_batch_query::PostgresCatalogNodeBatchQuery::new(
                    pool.clone(),
                ),
            ),
        },
    );
    let object_store = match ObjectStore::from_env().await {
        Ok(store) => Some(Arc::new(store)),
        Err(error) => {
            tracing::warn!(error = %error, "Object storage is unavailable; document HTTP routes are disabled");
            None
        }
    };
    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await?;
    let mcp_service = if let Some((mcp_port, gateway_config)) = gateway {
        let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], mcp_port))).await?;
        Some((
            listener,
            mcp_gateway_router(pool.clone(), gateway_config, graphql_schema.clone())
                .layer(middleware::from_fn(telemetry::trace_request)),
        ))
    } else {
        None
    };
    let (shutdown, signal) = watch::channel(false);
    let web = axum::serve(
        listener,
        router(
            pool,
            Config {
                public_origin,
                frontend_origin,
                auth,
                object_store,
<<<<<<< HEAD
=======
                mcp_gateway_issuer,
                shutdown: Some(signal.clone()),
>>>>>>> 8e954271 (OIDCとイベント配信を堅牢化し文書の同時登録競合を防止)
            },
            graphql_schema,
        )
        .layer(middleware::from_fn(telemetry::trace_request)),
    )
    .with_graceful_shutdown(wait_for_shutdown(signal.clone()));
    let mcp = async {
        if let Some((listener, router)) = mcp_service {
            axum::serve(listener, router)
                .with_graceful_shutdown(wait_for_shutdown(signal))
                .await?;
        }
        Ok::<(), std::io::Error>(())
    };
    let servers = async { tokio::try_join!(async { web.await }, mcp) };
    tokio::pin!(servers);
    let server_result = tokio::select! {
        result = &mut servers => result,
        _ = shutdown_signal() => {
            shutdown.send_replace(true);
            tokio::time::timeout(Duration::from_secs(15), &mut servers)
                .await
                .unwrap_or_else(|_| Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "API graceful shutdown timed out",
                )))
        }
    };
    let telemetry_result = telemetry.shutdown();
    server_result?;
    telemetry_result?;
    Ok(())
}

async fn wait_for_shutdown(mut signal: watch::Receiver<bool>) {
    let _ = signal.wait_for(|stopping| *stopping).await;
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            let _ = signal.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

fn configured_mcp_gateway(
    web_port: u16,
    public_origin: &str,
) -> std::io::Result<Option<(u16, McpGatewayConfig)>> {
    use std::io::{Error, ErrorKind};
    let read = |name| optional_env(name).map_err(Error::other);
    let Some(port) = read("MCP_GATEWAY_PORT")? else {
        return Ok(None);
    };
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0 && *port != web_port)
        .ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidInput,
                "MCP_GATEWAY_PORT must differ from PORT",
            )
        })?;
    let origin = read("MCP_GATEWAY_PUBLIC_ORIGIN")?;
    let backend_host = read("MCP_GATEWAY_HOST")?;
    let required = |name| {
        read(name)?
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, format!("{name} is required")))
    };
    let issuer = required("MCP_POMERIUM_ISSUER")?;
    let audience = required("MCP_POMERIUM_AUDIENCE")?;
    let jwks_url = required("MCP_POMERIUM_JWKS_URL")?;
    let config = McpGatewayConfig::new(
        origin.as_deref().unwrap_or(public_origin),
        backend_host.as_deref(),
        &issuer,
        &audience,
        &jwks_url,
    )?;
    Ok(Some((port, config)))
}

fn optional_env(name: &str) -> Result<Option<String>, env::VarError> {
    match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error),
    }
}
