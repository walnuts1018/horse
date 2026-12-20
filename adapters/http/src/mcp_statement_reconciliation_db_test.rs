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

    let transfer_tool = async |name, args: Value| {
        super::super::transfer_revisions::execute(&pool, &scopes, name, args.as_object().cloned())
            .await
            .unwrap()
    };
    let repayment_id = Uuid::from_u128(0x32);
    let cancel = json!({
        "household_id":household_id, "kind":"repayment", "transfer_id":repayment_id,
        "expected_revision":1, "reason":"Wrong repayment record",
        "idempotency_key":"bank-repayment-cancellation"
    });
    assert_eq!(
        transfer_tool("cancel_transfer", cancel.clone())
            .await
            .is_error,
        Some(true)
    );

    let account_page = async |account, cursor, limit| {
        bookkeeping_postgres::account_balance_analysis::account_balance_analysis_for_period(
            &pool,
            household_id,
            Uuid::from_u128(account),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            "2026-11-01T00:00:00Z".parse().unwrap(),
            cursor,
            limit,
        )
        .await
        .unwrap()
    };
    let account_history = async |account| account_page(account, None, 10).await;
    let loan_balance = async || {
        let rows = bookkeeping_postgres::loan_balance_query::list(&pool, household_id)
            .await
            .unwrap();
        let [row] = rows.as_slice() else {
            panic!("expected one loan")
        };
        row.balance_yen
    };
    assert_eq!(loan_balance().await, 400);
    assert_eq!(account_history(0x41).await.closing_balance_yen, -400);
    assert_eq!(account_history(0x42).await.closing_balance_yen, 400);

    let linked = here(
        "list_unmatched_observations",
        json!({"household_id":household_id, "state":"linked", "limit":25}),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    let unlink = json!({
        "household_id":household_id,
        "observation_id":Uuid::from_u128(0x174),
        "expected_version":listed_version(&linked, 0x174),
        "transfer_id":repayment_id,
    });
    let mut wrong_target = unlink.clone();
    wrong_target["transfer_id"] = json!(Uuid::from_u128(0x31));
    assert!(here("unlink_observation", wrong_target).await.is_err());
    let released = here("unlink_observation", unlink)
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(released["linked_entity_id"], Value::Null);
    assert_eq!(loan_balance().await, 400);
    assert_eq!(account_history(0x42).await.closing_balance_yen, 400);

    let candidate_page = async |cursor: Option<String>| {
        targets(
            &schema,
            &pool,
            &actor,
            &scopes,
            json!({
                "household_id":household_id,"observation_id":Uuid::from_u128(0x174),
                "expected_version":released["version"],"target_kind":"loan_or_repayment",
                "limit":1,"cursor":cursor,
            })
            .as_object()
            .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let before_cancellation = candidate_page(None).await;
    assert_eq!(
        before_cancellation["targets"][0]["ledger_entry_id"],
        repayment.as_str()
    );
    let old_cursor = before_cancellation["page_info"]["next_cursor"]
        .as_str()
        .unwrap()
        .to_owned();

    let cancelled = transfer_tool("cancel_transfer", cancel.clone())
        .await
        .structured_content
        .unwrap();
    assert_eq!(cancelled["transfer"]["state"], "cancelled");
    assert_eq!(loan_balance().await, 700);
    let source = account_history(0x41).await;
    let destination = account_history(0x42).await;
    assert_eq!(source.closing_balance_yen, -700);
    assert_eq!(destination.closing_balance_yen, 700);
    for (account, original_balance, expected) in [(source, -400, -300), (destination, 400, 300)] {
        let mut reversals = account
            .changes
            .iter()
            .filter(|change| change.source_kind == "REPAYMENT_CANCELLATION");
        let reversal = reversals.next().unwrap();
        assert_eq!(reversal.amount_yen, expected);
        assert_eq!(reversal.source_id, repayment_id);
        assert_eq!(reversal.description, "返済の取消");
        let original = account
            .changes
            .iter()
            .find(|change| change.source_kind == "TRANSFER" && change.source_id == repayment_id)
            .unwrap();
        assert_eq!(original.occurred_at, reversal.occurred_at);
        assert!(original.journal_id > reversal.journal_id);
        assert_eq!(original.balance_yen, original_balance);
        assert_eq!(reversal.balance_yen, original_balance + expected);
        let paged = account_page(account.account_id.as_u128(), Some(reversal.journal_id), 1).await;
        assert_eq!(paged.changes[0].journal_id, original.journal_id);
        assert!(reversals.next().is_none());
    }
    assert_eq!(
        transfer_tool("cancel_transfer", cancel)
            .await
            .structured_content
            .unwrap()["replayed"],
        true,
    );
    assert_eq!(account_history(0x42).await.closing_balance_yen, 700);

    let rows = unmatched().await;
    let relink = link(&rows, 0x174, transfer_target(repayment.as_str(), 0x41));
    assert!(here("link_observation", relink).await.is_err());
    let mut conn = pool.get().await.unwrap();
    let history = sql_query(
        "SELECT count(*) AS count FROM source_observation_actions
         WHERE transfer_id = '00000000-0000-0000-0000-000000000032' AND action = 'unlink'",
    )
    .get_result::<Count>(&mut conn)
    .await
    .unwrap();
    assert_eq!(history.count, 1);
    let reversals = sql_query(
        "SELECT count(*) AS count FROM journals WHERE source_kind = 'REPAYMENT_CANCELLATION'",
    )
    .get_result::<Count>(&mut conn)
    .await
    .unwrap();
    assert_eq!(reversals.count, 1);

    conn.batch_execute(
        "INSERT INTO journals (id, household_id, source_kind, source_id, occurred_at, created_by, idempotency_key)
         VALUES ('00000000-0000-0000-0000-000000000024','00000000-0000-0000-0000-000000000001',
                 'TRANSFER','00000000-0000-0000-0000-000000000033','2026-10-17T04:00:00Z',
                 '00000000-0000-0000-0000-000000000002','candidate-page-non-loan');
         INSERT INTO transfers (id,household_id,journal_id,from_member_id,to_member_id,kind,amount_yen,description,created_by,review_status)
         SELECT source_id,household_id,id,created_by,'00000000-0000-0000-0000-000000000003',
                'GIFT',42,'Unrelated gift',created_by,'confirmed' FROM journals WHERE id='00000000-0000-0000-0000-000000000024';
         INSERT INTO ledger_entries (id,household_id,journal_id,source_kind,source_id,occurred_at,description,amount_yen,from_member_id)
         SELECT '00000000-0000-0000-0000-000000000053',household_id,id,source_kind,source_id,occurred_at,
                'Unrelated gift',42,created_by FROM journals WHERE id='00000000-0000-0000-0000-000000000024';",
    ).await.unwrap();
    drop(conn);
    let first = candidate_page(None).await;
    assert!(first["targets"].as_array().unwrap().is_empty());
    assert_eq!(first["page_info"]["has_next_page"], true);
    assert_eq!(candidate_page(Some(old_cursor)).await, first);
    let next = candidate_page(Some(
        first["page_info"]["next_cursor"]
            .as_str()
            .unwrap()
            .to_owned(),
    ))
    .await;
    assert_eq!(next["targets"][0]["ledger_entry_id"], loan.as_str());
    assert_eq!(next["page_info"]["has_next_page"], false);
    postgres.terminate().await.unwrap();
}
