use std::sync::Arc;

use bookkeeping_application::{
    purchase_node_batch_query::PurchaseNodeBatchQuery, purchase_search_query::PurchaseSearchQuery,
};
use bookkeeping_postgres::purchase_node_batch_query::PostgresPurchaseNodeBatchQuery;
use cross_context_postgres::purchase_search_query::PostgresPurchaseSearchQuery;
use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
use household_application::household_query::HouseholdQuery;
use household_postgres::household_query::PostgresHouseholdQuery;

use super::super::read_tools::{self, ReadParameters};
use super::*;

#[tokio::test]
async fn purchase_id_round_trips_between_mcp_tools_and_replays() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES ('00000000-0000-0000-0000-000000000001', 'Test');
         INSERT INTO members (id, oidc_subject, display_name)
         VALUES ('00000000-0000-0000-0000-000000000010', 'purchase-id-test', 'Writer');
         INSERT INTO household_members (household_id, member_id, role)
         VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER');",
    )
    .await
    .unwrap();
    drop(conn);

    let search: Arc<dyn PurchaseSearchQuery> =
        Arc::new(PostgresPurchaseSearchQuery::new(pool.clone()));
    let nodes: Arc<dyn PurchaseNodeBatchQuery> =
        Arc::new(PostgresPurchaseNodeBatchQuery::new(pool.clone()));
    let memberships: Arc<dyn HouseholdQuery> = Arc::new(PostgresHouseholdQuery::new(pool.clone()));
    let schema = async_graphql::Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(search)
        .data(nodes)
        .data(memberships)
        .finish();
    let household_id = Uuid::from_u128(1);
    let households = [HouseholdContext {
        household_id,
        name: "Test".to_owned(),
        actor_id: Uuid::from_u128(0x10),
    }];
    let actor = VerifiedMcpActor("purchase-id-test".to_owned());

    let input = json!({
        "household_id": household_id,
        "merchant": "Shop",
        "occurred_on": "2026-12-19",
        "items": [{"name": "Apple", "amount_yen": 500}],
        "idempotency_key": "purchase-id-test",
    });
    let create = async || {
        execute(&pool, &actor, &households, input.as_object().cloned())
            .await
            .unwrap()
            .structured_content
            .unwrap()
    };
    let created = create().await;
    let purchase_id = created["purchase_id"].as_str().unwrap();
    let uuid = horse_graphql_api::node_id::decode(
        purchase_id,
        horse_graphql_api::node_id::NodeKind::Purchase,
    )
    .unwrap();
    assert_eq!(created["created"], true);
    assert_eq!(
        create().await,
        json!({"purchase_id": purchase_id, "created": false}),
    );

    let read = async |tool, args: Value| {
        read_tools::execute(&schema, &pool, &households, tool, args.as_object().cloned())
            .await
            .unwrap()
            .structured_content
            .unwrap()
    };
    let found = read(
        ReadParameters::Purchases,
        json!({"household_id": household_id, "query": "Shop", "response_format": "snake_case"}),
    )
    .await;
    assert_eq!(found["total_count"], 1);
    assert_eq!(found["purchases"][0]["id"], purchase_id);
    for supplied in [purchase_id.to_owned(), uuid.to_string()] {
        let found = read(
            ReadParameters::Purchase,
            json!({"household_id": household_id, "purchase_id": supplied}),
        )
        .await;
        assert_eq!(found["purchase"]["id"], purchase_id);
    }
    assert_eq!(
        read(
            ReadParameters::Purchase,
            json!({"household_id": household_id, "idempotency_key": "purchase-id-test"}),
        )
        .await,
        json!({"purchase_id": purchase_id, "registration_status": "committed"}),
    );
    let pending = read(
        ReadParameters::Pending,
        json!({"household_id": household_id}),
    )
    .await;
    assert_eq!(pending["purchases"][0]["purchase_id"], purchase_id);

    let criteria = || {
        json!({
            "date": "2026-12-19",
            "merchant": "Shop",
            "amount_yen": 500,
        })
    };
    let mut mcp_input = criteria();
    mcp_input["household_id"] = json!(household_id);
    let candidates = read(ReadParameters::DuplicateCandidates, mcp_input).await;
    let raw_household_id = horse_graphql_api::encode_household_id(household_id);
    let web = crate::purchase_duplicate_candidates::web_response(
        &pool,
        raw_household_id.as_str(),
        households[0].actor_id,
        serde_json::from_value(criteria()).unwrap(),
    )
    .await;
    assert_eq!(web.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(web.into_body(), 8192).await.unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), candidates);
    assert_eq!(candidates["candidates"][0]["purchase_id"], purchase_id);
    assert_eq!(candidates["candidates"][0]["items"][0]["name"], "Apple");
    let denied = crate::purchase_duplicate_candidates::web_response(
        &pool,
        raw_household_id.as_str(),
        Uuid::from_u128(0x20),
        serde_json::from_value(criteria()).unwrap(),
    )
    .await;
    assert_eq!(denied.status(), axum::http::StatusCode::NOT_FOUND);

    let filters =
        || json!({"merchant": "Shop", "minimum_amount_yen": -100, "maximum_amount_yen": 500});
    let mut mcp_page = read(
        ReadParameters::Pending,
        json!({"household_id": household_id, "filters": filters()}),
    )
    .await;
    assert_eq!(mcp_page["purchases"][0]["purchase_id"], purchase_id);
    let object = mcp_page.as_object_mut().unwrap();
    object.remove("purchases");
    object.remove("has_more");
    object.remove("next_cursor");
    let summary = crate::mcp::pending_review_reads::summary(
        &pool,
        household_id,
        households[0].actor_id,
        serde_json::from_value(filters()).unwrap(),
    )
    .await;
    assert_eq!(summary.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(summary.into_body(), 8192)
        .await
        .unwrap();
    let web: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(web, mcp_page);
    assert_eq!(web["count"], 1);
    assert_eq!(web["total_yen"], 500);
    assert_eq!(web["unknown_payer_yen"], 500);

    postgres.terminate().await.unwrap();
}
