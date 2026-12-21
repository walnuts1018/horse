use std::sync::Arc;

use bookkeeping_application::purchase_search_query::PurchaseSearchQuery;
use cross_context_postgres::purchase_search_query::PostgresPurchaseSearchQuery;
use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};

use super::*;

const EXTRA_FIXTURE: &str = "
INSERT INTO members (id, display_name, oidc_subject)
VALUES ('00000000-0000-0000-0000-000000000005', 'Burden member', 'filters-member');
INSERT INTO household_members (household_id, member_id, role)
VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000005', 'MEMBER');
INSERT INTO purchases (id, household_id, occurred_at, merchant, status, revision, allocation_rule_version,
    created_by, date_precision, review_status, created_by_kind, confirmed_by_member_id, confirmed_at)
SELECT '00000000-0000-0000-0000-000000000016', household_id, occurred_at, merchant, status, revision,
    allocation_rule_version, created_by, date_precision, review_status, created_by_kind,
    confirmed_by_member_id, confirmed_at
FROM purchases WHERE id = '00000000-0000-0000-0000-000000000010';
INSERT INTO purchase_items (id, household_id, purchase_id, name, category_id, amount_yen)
VALUES ('00000000-0000-0000-0000-000000000026', '00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000016', 'Tea', '00000000-0000-0000-0000-000000000007', 500);
INSERT INTO purchase_payers (household_id, purchase_id, kind, member_id)
VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000016',
    'MEMBER', '00000000-0000-0000-0000-000000000003');
UPDATE purchase_item_member_allocations SET member_id = '00000000-0000-0000-0000-000000000005'
WHERE purchase_id = '00000000-0000-0000-0000-000000000010';
INSERT INTO purchase_item_member_allocations (household_id, purchase_id, item_id, member_id, weight, amount_yen)
VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000016',
    '00000000-0000-0000-0000-000000000026', '00000000-0000-0000-0000-000000000005', 1, 500);
INSERT INTO source_documents (id, household_id, sha256, object_key, mime_type, source_kind, original_filename, created_by)
VALUES ('00000000-0000-0000-0000-000000000040', '00000000-0000-0000-0000-000000000001',
    repeat('a', 64), 'filter-test/receipt', 'image/jpeg', 'receipt', 'receipt.jpg', '00000000-0000-0000-0000-000000000003');
INSERT INTO evidence_links (id, household_id, source_document_id, entity_kind, entity_id, created_by)
VALUES
    ('00000000-0000-0000-0000-000000000041', '00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000040', 'purchase', '00000000-0000-0000-0000-000000000010',
    '00000000-0000-0000-0000-000000000003'),
    ('00000000-0000-0000-0000-000000000042', '00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000040', 'purchase', '00000000-0000-0000-0000-000000000016',
    '00000000-0000-0000-0000-000000000003');
INSERT INTO categories (id, household_id, name)
SELECT '00000000-0000-0000-0000-000000000008', id, 'Discounts'
FROM households WHERE id = '00000000-0000-0000-0000-000000000001';
INSERT INTO purchase_items (id, household_id, purchase_id, name, category_id, amount_yen)
SELECT '00000000-0000-0000-0000-000000000027', household_id, id, 'Cancelled discount',
    '00000000-0000-0000-0000-000000000008', -100
FROM purchases WHERE id = '00000000-0000-0000-0000-000000000016';
INSERT INTO purchase_item_member_allocations
    (household_id, purchase_id, item_id, member_id, weight, amount_yen)
SELECT household_id, purchase_id, id, '00000000-0000-0000-0000-000000000005', 1, amount_yen
FROM purchase_items WHERE id = '00000000-0000-0000-0000-000000000027';
INSERT INTO recorded_purchase_adjustments (id, operation_id, household_id, purchase_id, occurred_at,
    payer_kind, payer_member_id, amount_delta_yen, reason, created_by, cancelled_item_id)
SELECT fix.id::uuid, fix.id::uuid, p.household_id, p.id, '2026-02-01 00:00Z',
       'MEMBER', p.created_by, fix.yen, fix.reason, p.created_by, fix.item_id::uuid
FROM purchases p CROSS JOIN (VALUES
    ('00000000-0000-0000-0000-000000000033', 100, 'Cancel discount',
        '00000000-0000-0000-0000-000000000027'),
    ('00000000-0000-0000-0000-000000000034', 250, 'Correct total', NULL)
) fix(id, yen, reason, item_id)
WHERE p.id = '00000000-0000-0000-0000-000000000016';
INSERT INTO recorded_purchase_adjustment_member_deltas
    (household_id, adjustment_id, member_id, amount_delta_yen)
SELECT household_id, id, '00000000-0000-0000-0000-000000000005', amount_delta_yen
FROM recorded_purchase_adjustments WHERE purchase_id = '00000000-0000-0000-0000-000000000016';
";

#[tokio::test]
async fn purchase_filters_match_web_and_preserve_cursor_and_empty_results() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(include_str!("purchase_audit_fixture.sql"))
        .await
        .unwrap();
    conn.batch_execute(EXTRA_FIXTURE).await.unwrap();
    drop(conn);

    let port: Arc<dyn PurchaseSearchQuery> =
        Arc::new(PostgresPurchaseSearchQuery::new(pool.clone()));
    let schema = async_graphql::Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(port)
        .finish();
    let household_id = Uuid::from_u128(1);
    let payer_id = Uuid::from_u128(3);
    let allocation_id = Uuid::from_u128(5);
    let entry = [HouseholdContext {
        household_id,
        name: "Example".into(),
        actor_id: payer_id,
    }];
    let category = encode(NodeKind::Category, Uuid::from_u128(7));
    let args = json!({
        "household_id": household_id,
        "category_id": category.as_str(),
        "payer_kind": "MEMBER",
        "payer_member_id": payer_id,
        "allocation_member_id": encode(NodeKind::Member, allocation_id).as_str(),
        "source_kind": "receipt",
        "has_evidence": true,
        "limit": 1,
        "response_format": "snake_case",
    });
    let read = async |arguments: Value| {
        execute(
            &schema,
            &pool,
            &entry,
            ReadParameters::Purchases,
            arguments.as_object().cloned(),
        )
        .await
    };
    let unpack = |result: CallToolResult| result.structured_content.unwrap();
    let first = unpack(read(args.clone()).await.unwrap());
    assert_eq!(first["total_count"], 2);
    let mut page_args = args.clone();
    page_args["cursor"] = first["page_info"]["next_cursor"].clone();
    assert!(page_args["cursor"].is_string());
    let second = unpack(read(page_args).await.unwrap());
    assert_eq!(second["total_count"], 2);
    assert_eq!(
        second["page_info"],
        json!({"has_next_page":false, "next_cursor":null})
    );

    let web = schema
        .execute(
            Request::new(
                "query($filter: PurchaseFilter!) {
            purchases(filter: $filter, first: 10) { edges { node { id } } totalCount }
        }",
            )
            .variables(Variables::from_json(json!({"filter":{
                "householdId": encode_household_id(household_id).as_str(),
                "categoryId": category.as_str(),
                "payerKind": "MEMBER",
                "payerMemberId": encode(NodeKind::Member, payer_id).as_str(),
                "allocationMemberId": encode(NodeKind::Member, allocation_id).as_str(),
                "sourceKind": "RECEIPT",
                "hasEvidence": true,
            }})))
            .data(Actor(payer_id)),
        )
        .await;
    assert!(web.errors.is_empty(), "{:?}", web.errors);
    let web = web.data.into_json().unwrap();
    assert_eq!(web["purchases"]["totalCount"], 2);
    assert_eq!(
        first["purchases"][0]["id"],
        web["purchases"]["edges"][0]["node"]["id"]
    );
    assert_eq!(
        second["purchases"][0]["id"],
        web["purchases"]["edges"][1]["node"]["id"]
    );
    assert_ne!(first["purchases"][0]["id"], second["purchases"][0]["id"]);

    let mut no_receipt = args.clone();
    no_receipt["source_kind"] = json!("bank");
    let empty = unpack(read(no_receipt).await.unwrap());
    assert_eq!(empty["total_count"], 0);
    assert_eq!(empty["purchases"], json!([]));
    assert_eq!(
        empty["page_info"],
        json!({"has_next_page":false, "next_cursor":null})
    );
    let uncategorized = unpack(
        read(json!({
            "household_id": household_id,
            "uncategorized": true,
            "payer_kind": "UNKNOWN",
            "has_evidence": false,
            "response_format": "snake_case",
        }))
        .await
        .unwrap(),
    );
    assert_eq!(uncategorized["total_count"], 1);
    assert_eq!(
        uncategorized["purchases"][0]["id"],
        encode(NodeKind::Purchase, Uuid::from_u128(0x11)).as_str(),
    );

    let amount_filter = |minimum, maximum| {
        json!({
            "household_id": household_id,
            "category_id": category.as_str(),
            "minimum_amount_yen": minimum,
            "maximum_amount_yen": maximum,
            "response_format": "snake_case",
        })
    };
    let mut effective_filter = amount_filter(750, 750);
    effective_filter["amount_target"] = json!("EFFECTIVE_PURCHASE");
    let effective = unpack(read(effective_filter.clone()).await.unwrap());
    let adjusted_node = encode(NodeKind::Purchase, Uuid::from_u128(0x16));
    assert_eq!(effective["total_count"], 1);
    assert_eq!(effective["purchases"][0]["id"], adjusted_node.as_str());
    assert_eq!(
        effective["purchases"][0]["effective_settlement"]["total_yen"],
        750
    );

    let web = schema
        .execute(
            Request::new(
                "query($filter: PurchaseFilter!, $itemFilter: PurchaseFilter!) {
                    purchases(filter: $filter, first: 10) {
                        edges { node { ...PurchaseTestFields } }
                        totalCount
                    }
                    filtered: purchases(filter: $itemFilter, first: 1) {
                        edges {
                            node { ...PurchaseTestFields }
                            matchingItems { name amountYen }
                        }
                        totalItemCount
                    }
                }
                fragment PurchaseTestFields on Purchase {
                    id
                    totalYen
                    items { name amountYen }
                    effectiveSettlement { totalYen memberAmounts { memberId amountYen } }
                }",
            )
            .variables(Variables::from_json(json!({
                "filter": {
                    "householdId": encode_household_id(household_id).as_str(),
                    "categoryId": category.as_str(),
                    "minimumAmount": 750,
                    "maximumAmount": 750,
                    "amountTarget": "EFFECTIVE_PURCHASE",
                },
                "itemFilter": {
                    "householdId": encode_household_id(household_id).as_str(),
                    "categoryId": category.as_str(),
                    "search": "Tea",
                    "amountTarget": "ITEM",
                },
            })))
            .data(Actor(payer_id)),
        )
        .await;
    assert!(web.errors.is_empty(), "{:?}", web.errors);
    let node = web.data.into_json().unwrap();
    assert_eq!(node["purchases"]["totalCount"], 1);
    assert_eq!(
        node["purchases"]["edges"][0]["node"]["id"],
        adjusted_node.as_str()
    );
    assert_eq!(
        node["purchases"]["edges"][0]["node"]["effectiveSettlement"]["totalYen"],
        750
    );

    let whole = &node["purchases"]["edges"][0]["node"];
    let filtered = &node["filtered"]["edges"][0];
    assert_eq!(whole["items"].as_array().unwrap().len(), 2);
    assert_eq!(node["filtered"]["totalItemCount"], 1);
    assert_eq!(
        filtered["matchingItems"],
        json!([{"name":"Tea","amountYen":500}])
    );
    assert_eq!(filtered["node"]["items"], filtered["matchingItems"]);
    assert_eq!(filtered["node"]["id"], whole["id"]);
    assert_eq!(filtered["node"]["totalYen"], whole["totalYen"]);
    assert_eq!(
        filtered["node"]["effectiveSettlement"],
        whole["effectiveSettlement"]
    );

    let recorded = unpack(read(amount_filter(500, 500)).await.unwrap());
    assert_eq!(recorded["total_count"], 1);
    assert_eq!(recorded["purchases"][0]["id"], adjusted_node.as_str());
    assert_eq!(
        unpack(read(amount_filter(750, 750)).await.unwrap())["total_count"],
        0
    );
    effective_filter["category_id"] =
        json!(encode(NodeKind::Category, Uuid::from_u128(8)).as_str());
    assert_eq!(
        unpack(read(effective_filter).await.unwrap())["total_count"],
        0
    );

    let mut conflicting = args;
    conflicting["uncategorized"] = json!(true);
    let error = read(conflicting).await.unwrap_err();
    assert_eq!(error.data.unwrap()["field"], "uncategorized");

    let denied = [HouseholdContext {
        actor_id: Uuid::from_u128(4),
        ..entry[0].clone()
    }];
    assert!(
        execute(
            &schema,
            &pool,
            &denied,
            ReadParameters::Purchases,
            json!({"household_id": household_id, "has_evidence": true})
                .as_object()
                .cloned(),
        )
        .await
        .is_err()
    );
    postgres.terminate().await.unwrap();
}
