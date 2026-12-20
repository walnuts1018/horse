use std::sync::Arc;

use cross_context_application::{
    financial_mutations::FinancialMutationsHandler, node_financial_batch::NodeFinancialBatchQuery,
    settlement_workflow::SettlementWorkflow,
};
use cross_context_postgres::{
    financial_command_result::load_transfer_ledger_entry_result,
    financial_mutations::PostgresFinancialMutations,
    node_financial_batch::PostgresNodeFinancialBatchQuery,
    settlement_workflow::PostgresSettlementWorkflow,
};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_graphql_api::{MutationError, MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
use household_application::household_query::HouseholdQuery;
use household_postgres::household_query::PostgresHouseholdQuery;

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
            .data(Arc::new(PostgresHouseholdQuery::new(pool.clone())) as Arc<dyn HouseholdQuery>)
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

    let context = [HouseholdContext {
        household_id,
        actor_id: borrower,
        name: "Test".into(),
    }];
    let transfer_tool = async |tool, args: Value| {
        super::super::transfer_revisions::execute(&pool, &context, tool, args.as_object().cloned())
            .await
            .unwrap()
    };
    let find = || {
        transfer_tool(
            "search_transfers",
            json!({"household_id": household_id, "kind": "repayment", "amount_yen": 550}),
        )
    };
    let found = find().await.structured_content.unwrap();
    let original = &found["transfers"][0];
    assert_eq!(original["editable"], false);
    assert_eq!(original["cancellable"], true);
    assert_eq!(original["revision"], 1);
    let repayment = Uuid::parse_str(original["transfer_id"].as_str().unwrap()).unwrap();
    #[derive(QueryableByName)]
    struct Counts {
        #[diesel(sql_type = BigInt)]
        original: i64,
        #[diesel(sql_type = BigInt)]
        effective: i64,
    }
    let settlement_adjustment_counts = async || {
        let mut conn = pool.get().await.unwrap();
        let counts = sql_query(
            "SELECT (SELECT count(*) FROM settlement_adjustments
                     WHERE household_id = $1 AND source_kind = 'REPAYMENT' AND source_id = $2)
                    AS original,
                    (SELECT count(*) FROM current_settlement_adjustments
                     WHERE household_id = $1 AND source_kind = 'REPAYMENT' AND source_id = $2)
                    AS effective",
        )
        .bind::<SqlUuid, _>(household_id)
        .bind::<SqlUuid, _>(repayment)
        .get_result::<Counts>(&mut *conn)
        .await
        .unwrap();
        (counts.original, counts.effective)
    };
    assert_eq!(settlement_adjustment_counts().await, (2, 2));
    let to_cancel = json!({
        "household_id": household_id,
        "kind": "repayment",
        "transfer_id": original["transfer_id"],
        "expected_revision": 1,
        "idempotency_key": "wrong-repayment-cancel",
        "reason": "Registered the wrong repayment",
    });
    let recovery = repay(451, "replacement-repayment");
    let (cancelled, raced) = tokio::join!(
        transfer_tool("cancel_transfer", to_cancel.clone()),
        call(borrower, write, recovery.clone()),
    );
    let cancelled = cancelled.structured_content.unwrap();
    assert_eq!(cancelled["transfer"]["state"], "cancelled");
    assert_eq!(cancelled["transfer"]["amount_yen"], 550);
    assert_eq!(cancelled["transfer"]["revision"], 2);
    assert_eq!(cancelled["replayed"], false);
    assert!(
        find().await.structured_content.unwrap()["transfers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let recovered = match raced {
        Ok(recovered) => recovered,
        Err(_) => call(borrower, write, recovery.clone()).await.unwrap(),
    };
    assert_eq!(recovered["loan"]["balance_yen"], 249);
    let recovery_replay = call(borrower, write, recovery).await.unwrap();
    assert_eq!(recovery_replay, recovered);
    assert_eq!(balances().await.unwrap()["loans"][0], recovered["loan"]);

    let direct = run_graphql(
        &schema,
        &context[0],
        "query ($id: ID!) { node(id: $id) { ... on LoanBalance { repaidYen balanceYen } } }",
        json!({"id": loan_id}),
        "node",
    )
    .await
    .unwrap();
    assert_eq!(direct, json!({"repaidYen": 751, "balanceYen": 249}));

    let ledger_id = decode(
        recovered["record_id"].as_str().unwrap(),
        NodeKind::LedgerEntry,
    )
    .unwrap();
    let ledger_entry = load_transfer_ledger_entry_result(&pool, household_id, ledger_id)
        .await
        .unwrap();
    assert_eq!(ledger_entry.loan.unwrap().balance_yen, 249);
    let replay = transfer_tool("cancel_transfer", to_cancel.clone())
        .await
        .structured_content
        .unwrap();
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["transfer"], cancelled["transfer"]);
    let mut changed_key = to_cancel;
    changed_key["idempotency_key"] = json!("second-cancellation");
    assert_eq!(
        transfer_tool("cancel_transfer", changed_key).await.is_error,
        Some(true)
    );
    assert_eq!(balances().await.unwrap()["loans"][0]["repaid_yen"], 751);
    assert_eq!(settlement_adjustment_counts().await, (2, 0));

    let search = transfer_tool(
        "search_transfers",
        json!({
            "household_id": household_id, "kind": "repayment",
            "amount_yen": 550, "include_cancelled": true
        }),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(search["transfers"][0]["state"], "cancelled");
    assert_eq!(search["transfers"][0]["cancellable"], false);
    postgres.terminate().await.unwrap();
}
