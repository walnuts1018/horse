use super::*;
use async_graphql::Schema as GraphqlSchema;
use bookkeeping_application::{
    purchase_mutations::PurchaseMutationHandler, purchase_search_query::PurchaseSearchQuery,
};
use cross_context_postgres::{
    purchase_mutations::PostgresPurchaseMutationHandler,
    purchase_search_query::PostgresPurchaseSearchQuery,
};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
use horse_postgres_common::schema::public::purchase_member_allocation_weights;

#[tokio::test]
async fn pending_edits_preserve_saved_allocation_unless_replaced_or_reset() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    pool.get().await.unwrap().batch_execute(
        "INSERT INTO households (id, name)
             VALUES ('00000000-0000-0000-0000-000000000001', 'Test');
         INSERT INTO members (id, oidc_subject, display_name)
             VALUES ('00000000-0000-0000-0000-000000000002', 'test-owner', 'A'),
                    ('00000000-0000-0000-0000-000000000003', 'test-member', 'B'),
                    ('00000000-0000-0000-0000-000000000006', 'test-active-member', 'C');
         INSERT INTO household_members (household_id, member_id, role)
             SELECT '00000000-0000-0000-0000-000000000001', id,
                    CASE WHEN display_name = 'A' THEN 'OWNER' ELSE 'MEMBER' END FROM members;
         INSERT INTO purchases (id, household_id, created_by, occurred_at, merchant, status,
                                allocation_rule_version, review_status)
             VALUES ('00000000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000001',
                     '00000000-0000-0000-0000-000000000002', '2026-01-10T01:00:00Z',
                     'Shop', 'DRAFT', 0, 'pending');
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
             SELECT '00000000-0000-0000-0000-000000000005', household_id, id, 'Item', 100 FROM purchases;
         INSERT INTO purchase_payers (purchase_id, household_id, kind, member_id)
             SELECT id, household_id, 'MEMBER', '00000000-0000-0000-0000-000000000003' FROM purchases;
         INSERT INTO purchase_member_allocation_weights (household_id, purchase_id, member_id, weight)
             SELECT p.household_id, p.id, m.id, CASE WHEN m.display_name = 'A' THEN 3 ELSE 1 END
             FROM purchases p CROSS JOIN members m WHERE m.display_name IN ('A', 'B');
         INSERT INTO purchase_item_member_allocations
                     (household_id, purchase_id, item_id, member_id, weight, amount_yen)
             SELECT w.household_id, w.purchase_id, i.id, w.member_id, 1, 50
             FROM purchase_member_allocation_weights w JOIN purchase_items i ON i.purchase_id = w.purchase_id;
         INSERT INTO household_member_allocation_defaults (household_id, effective_from, version, member_id, weight)
             SELECT household_id, '2026-01-01', 1, member_id,
                    CASE WHEN role = 'OWNER' THEN 1 ELSE 3 END FROM household_members
             WHERE member_id <> '00000000-0000-0000-0000-000000000003';
         UPDATE household_members SET left_at = '2026-01-11T01:00:00Z'
             WHERE member_id = '00000000-0000-0000-0000-000000000003';",
    ).await.unwrap();
    let household_id = Uuid::from_u128(1);
    let owner = Uuid::from_u128(2);
    let member = Uuid::from_u128(3);
    let purchase_id = Uuid::from_u128(4);
    let item_id = Uuid::from_u128(5);
    let active_member = Uuid::from_u128(6);
    let households = [HouseholdContext {
        household_id,
        actor_id: owner,
        name: "Test".into(),
    }];
    let mutations: Arc<dyn PurchaseMutationHandler> =
        Arc::new(PostgresPurchaseMutationHandler::new(pool.clone()));
    let purchases: Arc<dyn PurchaseSearchQuery> =
        Arc::new(PostgresPurchaseSearchQuery::new(pool.clone()));
    let schema = GraphqlSchema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(mutations)
        .data(purchases)
        .finish();
    let assert_allocation = async |expected_weights: &[(Uuid, i32)],
                                   expected_amounts: &[(Uuid, i64)]| {
        let stored = purchase_member_allocation_weights::table
            .filter(purchase_member_allocation_weights::household_id.eq(household_id))
            .filter(purchase_member_allocation_weights::purchase_id.eq(purchase_id))
            .select((
                purchase_member_allocation_weights::member_id,
                purchase_member_allocation_weights::weight,
            ))
            .order(purchase_member_allocation_weights::member_id)
            .load::<(Uuid, i32)>(&mut *pool.get().await.unwrap())
            .await
            .unwrap();
        assert_eq!(stored, expected_weights);
        let purchase = load_purchase_command_result(&pool, household_id, purchase_id)
            .await
            .unwrap();
        assert_eq!(purchase.total_yen, 100);
        assert_eq!(purchase.payer, Some(PurchasePayer::Member(member)));
        let mut amounts: Vec<_> = purchase.items[0]
            .member_allocations
            .iter()
            .map(|share| (share.member_id, share.amount_yen))
            .collect();
        amounts.sort_unstable();
        assert_eq!(amounts, expected_amounts);
    };
    let web_response = GraphqlSchema::execute(
        &schema,
        Request::new(EDIT)
            .data(Actor(owner))
            .variables(Variables::from_json(json!({
                "input": {
                    "householdId": encode_household_id(household_id).as_str(),
                    "purchaseId": encode(NodeKind::Purchase, purchase_id).as_str(),
                    "expectedRevision": 1,
                    "idempotencyKey": "web-merchant",
                    "occurredAt": "2026-01-10T01:00:00Z",
                    "merchant": "Web shop",
                    "recording": {"payer": {
                "kind": "MEMBER", "memberId": encode(NodeKind::Member, member).as_str()
            }},
                    "items": [{
                        "id": encode(NodeKind::PurchaseItem, item_id).as_str(),
                        "value": {"name": "Item", "amountYen": 100}
                    }]
                }
            }))),
    )
    .await;
    assert!(web_response.errors.is_empty(), "{:?}", web_response.errors);
    assert_eq!(
        web_response.data.into_json().unwrap()["editPendingPurchase"]["result"]["revision"],
        2
    );
    assert_allocation(&[(owner, 3), (member, 1)], &[(owner, 50), (member, 50)]).await;

    let mut mcp_edit = json!({
        "household_id": household_id,
        "purchase_id": purchase_id,
        "expected_revision": 2,
        "intent": "edit_pending",
        "idempotency_key": "mcp-merchant",
        "merchant": "MCP shop",
        "items": [{"item_id": item_id, "name": "Item", "amount_yen": 100}]
    });
    let mcp_send = async |input: &Value, next_revision: i32| {
        let result = run(&schema, &pool, &households, input.as_object().cloned())
            .await
            .unwrap()
            .structured_content
            .unwrap();
        assert_eq!(result["purchase"]["revision"], next_revision);
    };
    mcp_send(&mcp_edit, 3).await;
    assert_allocation(&[(owner, 3), (member, 1)], &[(owner, 50), (member, 50)]).await;

    mcp_edit["expected_revision"] = json!(3);
    mcp_edit["idempotency_key"] = json!("mcp-add-item");
    mcp_edit["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "New item", "amount_yen": 0}));
    let error = run(&schema, &pool, &households, mcp_edit.as_object().cloned())
        .await
        .unwrap_err();
    assert_eq!(error.data.unwrap()["code"], "BAD_INPUT");
    assert!(error.message.contains("在籍中のメンバー"));
    mcp_edit["items"].as_array_mut().unwrap().pop();

    mcp_edit["idempotency_key"] = json!("mcp-reset-item-weights");
    mcp_edit["items"][0]["member_allocations"] = json!([]);
    let error = run(&schema, &pool, &households, mcp_edit.as_object().cloned())
        .await
        .unwrap_err();
    assert_eq!(error.data.unwrap()["code"], "BAD_INPUT");
    assert!(error.message.contains("在籍中のメンバー"));
    mcp_edit["items"][0]
        .as_object_mut()
        .unwrap()
        .remove("member_allocations");

    mcp_edit["idempotency_key"] = json!("mcp-replace-weights");
    mcp_edit["member_allocations"] = json!([{"member_id": member, "weight": 1}]);
    assert!(
        run(&schema, &pool, &households, mcp_edit.as_object().cloned())
            .await
            .is_err()
    );
    assert_allocation(&[(owner, 3), (member, 1)], &[(owner, 50), (member, 50)]).await;

    mcp_edit["member_allocations"] = json!([{"member_id": active_member, "weight": 1}]);
    mcp_send(&mcp_edit, 4).await;
    assert_allocation(&[(active_member, 1)], &[(owner, 50), (member, 50)]).await;

    mcp_edit["expected_revision"] = json!(4);
    mcp_edit["idempotency_key"] = json!("mcp-reset-weights");
    mcp_edit["member_allocations"] = json!([]);
    mcp_edit["items"][0]["member_allocations"] = json!([]);
    mcp_send(&mcp_edit, 5).await;
    assert_allocation(
        &[(owner, 1), (active_member, 3)],
        &[(owner, 25), (active_member, 75)],
    )
    .await;

    mcp_edit["expected_revision"] = json!(5);
    mcp_edit["idempotency_key"] = json!("mcp-change-payer");
    mcp_edit["payer"] = Value::Null;
    assert!(
        run(&schema, &pool, &households, mcp_edit.as_object().cloned())
            .await
            .is_err()
    );

    mcp_edit["payer"] = json!({"kind":"unknown"});
    mcp_send(&mcp_edit, 6).await;
    let purchase = load_purchase_command_result(&pool, household_id, purchase_id)
        .await
        .unwrap();
    assert_eq!(purchase.payer, Some(PurchasePayer::Unknown));

    postgres.terminate().await.unwrap();
}
