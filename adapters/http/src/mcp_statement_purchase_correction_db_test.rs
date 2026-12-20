use async_graphql::{Request, Variables};
use bookkeeping_application::{
    purchase_mutations::PurchaseMutationHandler, purchase_search_query::PurchaseSearchQuery,
};
use cross_context_postgres::{
    purchase_mutations::PostgresPurchaseMutationHandler,
    purchase_search_query::PostgresPurchaseSearchQuery,
};
use diesel::{QueryableByName, sql_query, sql_types::BigInt};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_graphql_api::{
    Actor, MutationRoot, QueryRoot, encode_household_id, subscriptions::SubscriptionRoot,
};

use super::*;

#[derive(QueryableByName)]
struct Counts {
    #[diesel(sql_type = BigInt)]
    corrections: i64,
    #[diesel(sql_type = BigInt)]
    confirmations: i64,
    #[diesel(sql_type = BigInt)]
    journals: i64,
    #[diesel(sql_type = BigInt)]
    revision: i64,
}

async fn counts(pool: &PgPool) -> [i64; 4] {
    let mut conn = pool.get().await.unwrap();
    let actual = sql_query("SELECT (SELECT count(*) FROM purchase_corrections) AS corrections,
            (SELECT count(*) FROM source_confirmations) AS confirmations,
            (SELECT count(*) FROM journals) AS journals,
            (SELECT revision FROM purchases WHERE id='00000000-0000-0000-0000-000000000004') AS revision")
        .get_result::<Counts>(&mut conn).await.unwrap();
    [
        actual.corrections,
        actual.confirmations,
        actual.journals,
        actual.revision,
    ]
}

#[tokio::test]
async fn statement_correction_previews_roll_back_and_apply_only_the_confirmed_current_effect() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(include_str!("mcp_statement_reconciliation_fixture.sql"))
            .await
            .unwrap();
        conn.batch_execute(include_str!(
            "mcp_statement_purchase_correction_fixture.sql"
        ))
        .await
        .unwrap();
    }
    let household_id = Uuid::from_u128(1);
    let member_id = Uuid::from_u128(2);
    let purchase_id = encode(NodeKind::Purchase, Uuid::from_u128(4));
    let actor = VerifiedMcpActor("reconciliation-owner".to_owned());
    let authorized = [HouseholdContext {
        household_id,
        actor_id: member_id,
        name: "Reconciliation".to_owned(),
    }];
    let unmatched = async || {
        observation_tools::execute(
            &pool,
            &actor,
            &authorized,
            "list_unmatched_observations",
            json!({"household_id":household_id,"limit":25})
                .as_object()
                .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let version = |rows: &Value, id| {
        let id = Uuid::from_u128(id).to_string();
        rows["observations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["observation_id"] == id)
            .unwrap()["version"]
            .clone()
    };
    let call = async |name, input: Value| {
        execute(&pool, &actor, &authorized, name, input.as_object().cloned()).await
    };
    let preview_args = |rows: &Value, id, revision| {
        json!({"household_id":household_id,"purchase_id":purchase_id.as_str(),
            "expected_purchase_revision":revision,"observation_id":Uuid::from_u128(id),
            "expected_observation_version":version(rows, id),"reason":"Apply the statement refund",
        })
    };
    let preview = async |rows: &Value, id, revision| {
        call(PREVIEW, preview_args(rows, id, revision))
            .await
            .unwrap()
            .structured_content
            .unwrap()
    };
    let approval = |report: &Value, id, confirmed| {
        json!({
            "household_id":household_id,"purchase_id":purchase_id.as_str(),"observation_id":Uuid::from_u128(id),
            "preview_id":report["preview_id"],"confirmed":confirmed,
        })
    };

    let observations = unmatched().await;
    let old = preview(&observations, 0x72, 1).await;
    assert_eq!(old["summary"]["amount_delta_yen"], -500);
    assert_eq!(old["summary"]["effective_period_start"], "2026-10-01");
    assert_ne!(
        old["summary"]["settlement_before"],
        old["summary"]["settlement_after"]
    );
    assert_eq!(old["applied"], false);
    assert_eq!(counts(&pool).await, [1, 1, 3, 1]);
    assert!(call(APPLY, approval(&old, 0x72, false)).await.is_err());
    assert!(call(APPLY, approval(&old, 0x75, true)).await.is_err());
    assert_eq!(counts(&pool).await, [1, 1, 3, 1]);

    let handler: Arc<dyn PurchaseMutationHandler> =
        Arc::new(PostgresPurchaseMutationHandler::new(pool.clone()));
    let reader: Arc<dyn PurchaseSearchQuery> =
        Arc::new(PostgresPurchaseSearchQuery::new(pool.clone()));
    let graphql = async_graphql::Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(handler)
        .data(reader)
        .finish();
    let web = async_graphql::Schema::execute(
        &graphql,
        Request::new(
            "mutation($input:CorrectPurchaseFromStatementInput!) {
        result:correctPurchaseFromStatement(input:$input) { __typename }
    }",
        )
        .variables(Variables::from_json(json!({"input":{
            "householdId":encode_household_id(household_id).as_str(),
            "target":{"purchase":{"purchaseId":purchase_id.as_str()}},
            "sourceDocumentId":Uuid::from_u128(0x63),"sourceReference":"row:2",
            "reason":"Refund recorded in Web","idempotencyKey":"test-web-refund",
        }})))
        .data(Actor(member_id)),
    )
    .await;
    assert!(web.errors.is_empty(), "{:?}", web.errors);
    assert_eq!(
        web.data.into_json().unwrap()["result"]["__typename"],
        "CorrectPurchaseSuccess"
    );
    assert_eq!(counts(&pool).await, [2, 2, 4, 2]);
    let stale_purchase = call(APPLY, approval(&old, 0x72, true)).await.unwrap_err();
    assert!(stale_purchase.message.contains("changed"));

    let old_line = preview(&observations, 0x72, 2).await;
    observation_tools::execute(
        &pool,
        &actor,
        &authorized,
        "ignore_observation",
        json!({"household_id":household_id,"observation_id":Uuid::from_u128(0x72),
            "expected_version":version(&observations, 0x72),"reason":"Do not apply this line"})
        .as_object()
        .cloned(),
    )
    .await
    .unwrap();
    let stale_line = call(APPLY, approval(&old_line, 0x72, true))
        .await
        .unwrap_err();
    assert!(stale_line.message.contains("changed"));
    assert_eq!(counts(&pool).await, [2, 2, 4, 2]);

    let old_extraction = preview(&observations, 0x75, 2).await;
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(include_str!(
            "mcp_statement_purchase_newer_observation_fixture.sql"
        ))
        .await
        .unwrap();
    }
    let refreshed = unmatched().await;
    assert_eq!(
        version(&refreshed, 0x75),
        version(&observations, 0x75),
        "The previous observation's own version does not change on re-extraction."
    );
    let superseded_preview = call(PREVIEW, preview_args(&refreshed, 0x75, 2))
        .await
        .unwrap_err();
    assert!(superseded_preview.message.contains("newer line"));
    let superseded_apply = call(APPLY, approval(&old_extraction, 0x75, true))
        .await
        .unwrap_err();
    assert!(superseded_apply.message.contains("newer line"));
    assert_eq!(counts(&pool).await, [2, 2, 4, 2]);

    let plan = preview(&refreshed, 0x77, 2).await;
    assert_eq!(
        plan["summary"]["amount_delta_yen"],
        old_extraction["summary"]["amount_delta_yen"]
    );
    let args = approval(&plan, 0x77, true);
    let result = call(APPLY, args.clone())
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(result["applied"], true);
    assert_eq!(result["summary"], plan["summary"]);
    assert!(
        decode(
            result["correction_id"].as_str().unwrap(),
            NodeKind::PurchaseCorrection
        )
        .is_ok()
    );
    assert_eq!(counts(&pool).await, [3, 3, 5, 3]);
    assert_eq!(
        call(APPLY, args).await.unwrap().structured_content.unwrap(),
        result
    );
    assert_eq!(counts(&pool).await, [3, 3, 5, 3]);
    postgres.terminate().await.unwrap();
}
