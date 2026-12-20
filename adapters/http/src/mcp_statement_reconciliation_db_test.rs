use async_graphql::Schema as GraphqlSchema;
use cross_context_application::{
    ledger_query::LedgerQueryHandler,
    statement_refund_correction_query::StatementRefundCorrectionQuery,
};
use cross_context_postgres::{
    ledger_query_port::PostgresLedgerQueryHandler,
    statement_refund_correction_query::PostgresStatementRefundCorrectionQuery,
};
use diesel::{QueryableByName, sql_query, sql_types::BigInt};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_graphql_api::{
    MutationRoot, QueryRoot,
    node_id::{NodeKind, encode},
    subscriptions::SubscriptionRoot,
};
use household_application::household_query::HouseholdQuery;
use household_postgres::household_query::PostgresHouseholdQuery;

use super::*;

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[tokio::test]
async fn existing_refund_and_transfer_links_use_current_observation_and_preserve_financial_records()
{
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(include_str!("mcp_statement_reconciliation_fixture.sql"))
        .await
        .unwrap();
    drop(conn);

    let ledger: Arc<dyn LedgerQueryHandler> =
        Arc::new(PostgresLedgerQueryHandler::new(pool.clone()));
    let household: Arc<dyn HouseholdQuery> = Arc::new(PostgresHouseholdQuery::new(pool.clone()));
    let refunds: Arc<dyn StatementRefundCorrectionQuery> =
        Arc::new(PostgresStatementRefundCorrectionQuery::new(pool.clone()));
    let schema = GraphqlSchema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(ledger)
        .data(household)
        .data(refunds)
        .finish();
    let household_id = Uuid::from_u128(1);
    let member_id = Uuid::from_u128(2);
    let scopes = [HouseholdContext {
        household_id,
        actor_id: member_id,
        name: "Reconciliation".to_owned(),
    }];
    let actor = VerifiedMcpActor("reconciliation-owner".into());
    let here = async |name, object: Value| {
        observation_tools::execute(&pool, &actor, &scopes, name, object.as_object().cloned()).await
    };
    let unmatched = async || {
        here(
            "list_unmatched_observations",
            json!({"household_id":household_id,"limit":25}),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let observations = unmatched().await;
    let listed_version = |rows: &Value, id: u128| {
        let id = Uuid::from_u128(id).to_string();
        rows["observations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["observation_id"] == id)
            .unwrap()["version"]
            .clone()
    };
    let catalogue = async |id: u128, kind: &str| {
        targets(
            &schema,
            &pool,
            &actor,
            &scopes,
            json!({
                "household_id":household_id,"observation_id":Uuid::from_u128(id),
                "expected_version":listed_version(&observations, id),"target_kind":kind,
            })
            .as_object()
            .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let refund = catalogue(0x72, "refund_correction").await;
    let correction = encode(NodeKind::PurchaseCorrection, Uuid::from_u128(5));
    assert_eq!(refund["targets"][0]["correction_id"], correction.as_str());
    let loans = catalogue(0x73, "loan_or_repayment").await;
    let loan = encode(NodeKind::LedgerEntry, Uuid::from_u128(0x51));
    let repayment = encode(NodeKind::LedgerEntry, Uuid::from_u128(0x52));
    assert!(
        loans["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["ledger_entry_id"] == loan.as_str() && row["kind"] == "loan")
    );
    assert!(
        loans["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["ledger_entry_id"] == repayment.as_str() && row["kind"] == "repayment")
    );
    assert_eq!(loans["bank_accounts"].as_array().unwrap().len(), 2);
    let account = |id| encode(NodeKind::Account, Uuid::from_u128(id));
    let refund_target = json!({"kind":"refund_correction","correction_id":correction.as_str()});
    let transfer_target = |ledger_entry_id: &str, bank| {
        json!({
            "kind":"loan_or_repayment","ledger_entry_id":ledger_entry_id,
            "source_account_id":account(bank).as_str(),
        })
    };
    let link = |rows: &Value, id: u128, target: Value| {
        json!({
            "household_id":household_id,"observation_id":Uuid::from_u128(id),
            "expected_version":listed_version(rows, id),"target":target,
        })
    };
    let wrong_bank = here(
        "link_observation",
        link(&observations, 0x73, transfer_target(loan.as_str(), 0x42)),
    )
    .await
    .unwrap_err();
    assert!(wrong_bank.message.contains("does not match"));

    let not_owner = VerifiedMcpActor("reconciliation-member".into());
    let wrong_actor = observation_tools::execute(
        &pool,
        &not_owner,
        &scopes,
        "link_observation",
        link(&observations, 0x72, refund_target.clone())
            .as_object()
            .cloned(),
    )
    .await;
    assert!(wrong_actor.is_err());

    here(
        "ignore_observation",
        json!({"household_id":household_id,
            "observation_id":Uuid::from_u128(0x75),"reason":"Exclude duplicate",
            "expected_version":listed_version(&observations, 0x75),
        }),
    )
    .await
    .unwrap();
    let stale = here(
        "link_observation",
        link(&observations, 0x75, refund_target.clone()),
    )
    .await
    .unwrap_err();
    assert!(stale.message.contains("changed"));

    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(include_str!(
            "mcp_statement_reconciliation_newer_lines_fixture.sql"
        ))
        .await
        .unwrap();
    }
    let refreshed = unmatched().await;
    for (id, target) in [
        (0x72, refund_target.clone()),
        (0x73, transfer_target(loan.as_str(), 0x41)),
        (0x74, transfer_target(repayment.as_str(), 0x41)),
    ] {
        assert_eq!(
            listed_version(&refreshed, id),
            listed_version(&observations, id)
        );
        let superseded = here("link_observation", link(&refreshed, id, target))
            .await
            .unwrap_err();
        assert!(superseded.message.contains("no longer current"));
    }
    let linked = here("link_observation", link(&refreshed, 0x172, refund_target))
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(
        linked["target"]["purchase_id"],
        encode(NodeKind::Purchase, Uuid::from_u128(4)).as_str()
    );
    for (id, entry) in [(0x173, loan.as_str()), (0x174, repayment.as_str())] {
        let linked = here(
            "link_observation",
            link(&refreshed, id, transfer_target(entry, 0x41)),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap();
        assert_eq!(linked["target"]["ledger_entry_id"], entry);
    }
    let mut conn = pool.get().await.unwrap();
    for (table, expected) in [
        ("source_confirmations", 4),
        ("purchase_corrections", 1),
        ("transfers", 2),
        ("journals", 3),
    ] {
        let sql = format!("SELECT count(*) AS count FROM {table}");
        let row = sql_query(sql).get_result::<Count>(&mut conn).await.unwrap();
        assert_eq!(row.count, expected, "{table}");
    }
    drop(conn);
    postgres.terminate().await.unwrap();
}
