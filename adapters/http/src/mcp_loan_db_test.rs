use std::sync::Arc;

use cross_context_application::{
    financial_mutations::FinancialMutationsHandler, node_financial_batch::NodeFinancialBatchQuery,
    settlement_workflow::SettlementWorkflow,
};
use cross_context_postgres::{
    financial_mutations::PostgresFinancialMutations,
    node_financial_batch::PostgresNodeFinancialBatchQuery,
    settlement_workflow::PostgresSettlementWorkflow,
};
use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationError, MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};

use super::*;

#[tokio::test]
async fn loan_and_repayment_tools_share_the_web_ledger_and_recheck_outstanding_amount() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            "INSERT INTO households (id, name)
             VALUES ('00000000-0000-0000-0000-000000000001', 'Test');
             INSERT INTO members (id, oidc_subject, display_name) VALUES
               ('00000000-0000-0000-0000-000000000002', 'lender', 'Lender'),
               ('00000000-0000-0000-0000-000000000003', 'borrower', 'Borrower');
             INSERT INTO household_members (household_id, member_id, role, joined_at) VALUES
               ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER', '2020-01-01T00:00:00Z'),
               ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER', '2020-01-01T00:00:00Z');",
        )
        .await
        .unwrap();
    }
    let schema =
        Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
            .register_output_type::<MutationError>()
            .data(Arc::new(PostgresFinancialMutations::new(pool.clone()))
                as Arc<dyn FinancialMutationsHandler>)
            .data(Arc::new(PostgresNodeFinancialBatchQuery::new(pool.clone()))
                as Arc<dyn NodeFinancialBatchQuery>)
            .data(Arc::new(PostgresSettlementWorkflow::new(pool.clone()))
                as Arc<dyn SettlementWorkflow>)
            .finish();
    let household_id = Uuid::from_u128(1);
    let lender = Uuid::from_u128(2);
    let borrower = Uuid::from_u128(3);
    let at = (Utc::now() - chrono::Duration::minutes(5)).to_rfc3339();
    let call = async |actor_id, tool, args: Value| {
        let context = [HouseholdContext {
            household_id,
            actor_id,
            name: "Test".into(),
        }];
        execute(&schema, &pool, &context, tool, args.as_object().cloned())
            .await
            .map(|result| result.structured_content.unwrap())
    };
    let write = ManagementTool::Transfer;
    let loan = call(
        lender,
        write,
        json!({
            "household_id": household_id, "from_member_id": lender, "to_member_id": borrower,
            "amount_yen": 1000, "kind": "loan", "occurred_at": at, "idempotency_key": "real-loan",
        }),
    )
    .await
    .unwrap();
    assert_eq!(loan["money_moved"], false);
    let loan_id = loan["loan"]["loan_id"].as_str().unwrap();
    assert_ne!(loan["record_id"], loan["loan"]["loan_id"]);
    let balances = || {
        call(
            borrower,
            ManagementTool::LoanBalances,
            json!({"household_id": household_id}),
        )
    };
    let before = balances().await.unwrap();
    assert_eq!(before["loans"][0], loan["loan"]);
    assert_eq!(before["loans"][0]["balance_yen"], 1000);

    let repay = |amount, key: &str| {
        json!({
            "household_id": household_id, "loan_id": loan_id, "kind": "repayment",
            "from_member_id": borrower, "to_member_id": lender, "amount_yen": amount,
            "occurred_at": at, "idempotency_key": key,
        })
    };
    let request = repay(550, "real-repayment");
    let repaid = call(borrower, write, request.clone()).await.unwrap();
    assert_eq!(repaid["loan"]["loan_id"], loan["loan"]["loan_id"]);
    assert_eq!(repaid["loan"]["balance_yen"], 450);
    let replay = call(borrower, write, request).await.unwrap();
    assert_eq!(replay["record_id"], repaid["record_id"]);
    assert_eq!(balances().await.unwrap()["loans"][0]["repaid_yen"], 550);
    assert!(
        call(borrower, write, repay(451, "overpayment"))
            .await
            .is_err()
    );
    let mut wrong_direction = repay(50, "wrong-direction");
    wrong_direction["from_member_id"] = json!(lender);
    wrong_direction["to_member_id"] = json!(borrower);
    assert!(call(lender, write, wrong_direction).await.is_err());
    let (first, second) = tokio::join!(
        call(borrower, write, repay(300, "concurrent-a")),
        call(borrower, write, repay(300, "concurrent-b")),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    let after = balances().await.unwrap();
    assert_eq!(after["loans"][0]["principal_yen"], 1000);
    assert_eq!(after["loans"][0]["repaid_yen"], 850);
    assert_eq!(after["loans"][0]["balance_yen"], 150);
    postgres.terminate().await.unwrap();
}
