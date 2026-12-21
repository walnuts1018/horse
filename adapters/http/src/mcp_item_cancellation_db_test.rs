use super::*;
use diesel::{ExpressionMethods, QueryDsl, QueryableByName, sql_query, sql_types::BigInt};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::purchases;

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[tokio::test]
async fn cancelled_item_changes_its_exact_signed_burden_and_preserves_original_receipt() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(include_str!("mcp_item_cancellation_fixture.sql"))
        .await
        .unwrap();
    let household_id = Uuid::from_u128(1);
    let owner = Uuid::from_u128(2);
    let member = Uuid::from_u128(3);
    let purchase = Uuid::from_u128(4);
    let meal = Uuid::from_u128(0x14);
    let discount = Uuid::from_u128(0x15);
    let households = [HouseholdContext {
        household_id,
        actor_id: owner,
        name: "Fixture".into(),
    }];
    let schema = Schema::build(
        horse_graphql_api::QueryRoot,
        horse_graphql_api::MutationRoot,
        horse_graphql_api::subscriptions::SubscriptionRoot,
    )
    .finish();
    let input = |purchase_id, item_id, expected_revision, key| {
        json!({
            "household_id":household_id,"purchase_id":purchase_id,"expected_revision":expected_revision,
            "intent":"propose_item_cancellation", "cancel_item_id":item_id, "idempotency_key":key,
            "reason":"Correct receipt line"
        })
    };
    let metadata = |purchase_id, expected_revision, key, items| {
        json!({
            "household_id":household_id,"purchase_id":purchase_id,"expected_revision":expected_revision,
            "intent":"propose_item_metadata","item_metadata":items,"idempotency_key":key,
            "reason":"Correct item details"
        })
    };
    let propose =
        async |request: Value| run(&schema, &pool, &households, request.as_object().cloned()).await;
    let invoke = async |tool, args: Value| {
        crate::purchase_correction_approvals::mcp(&pool, tool, args.as_object().cloned(), |id| {
            (id == household_id).then_some(owner)
        })
        .await
        .map(|result| result.structured_content.unwrap())
    };
    let approval = async |request: Value| {
        let proposal = propose(request).await.unwrap().structured_content.unwrap();
        assert_eq!(proposal["applied"], false);
        let mut args =
            json!({"household_id":household_id,"proposal_ids":[proposal["proposal_id"]]});
        let preview = invoke("preview_purchase_correction_proposals", args.clone())
            .await
            .unwrap();
        assert!(preview["preview_id"].is_string(), "{preview}");
        args["preview_id"] = preview["preview_id"].clone();
        (args, preview)
    };
    let baseline = async || {
        cross_context_postgres::recorded_purchase_adjustment::read_recorded_purchase_baseline(
            &pool, owner, purchase,
        )
        .await
        .unwrap()
    };

    let unavailable = propose(input(
        Uuid::from_u128(5),
        Uuid::from_u128(0x16),
        1,
        "unsupported",
    ))
    .await
    .unwrap_err();
    assert_eq!(
        unavailable.data.unwrap()["code"],
        "item_cancellation_unavailable"
    );
    let (args, preview) = approval(input(purchase, discount, 1, "remove-discount-first")).await;
    assert_eq!(preview["changes"][0]["before_yen"], 800);
    assert_eq!(preview["changes"][0]["after_yen"], 900);
    assert_eq!(
        preview["changes"][0]["proposed"]["cancelledItem"]["name"],
        "Discount"
    );
    assert_eq!(
        preview["changes"][0]["proposed"]["effectiveBurdenChanges"],
        json!([
            {"memberId":owner,"displayName":"Owner","beforeYen":575,"afterYen":600},
            {"memberId":member,"displayName":"Member","beforeYen":225,"afterYen":300}
        ])
    );
    assert_ne!(preview["settlement_before"], preview["settlement_after"]);
    assert_eq!(baseline().await.total_yen, 800);

    diesel::update(purchases::table.find(purchase))
        .set(purchases::revision.eq(2_i64))
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(
        invoke("apply_purchase_correction_proposals", args)
            .await
            .is_err()
    );
    assert_eq!(baseline().await.total_yen, 800);
    let (args, preview) = approval(input(purchase, discount, 2, "remove-discount")).await;
    assert_eq!(
        invoke("apply_purchase_correction_proposals", args)
            .await
            .unwrap(),
        preview
    );
    assert_eq!(baseline().await.total_yen, 900);
    let active_items = super::super::read_tools::execute(
        &schema,
        &pool,
        &households,
        super::super::read_tools::ReadParameters::Items,
        json!({"household_id":household_id,"query":"Discount"})
            .as_object()
            .cloned(),
    )
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(active_items["items"], json!([]));
    assert_eq!(
        propose(input(purchase, discount, 3, "cancel-same-item-again"))
            .await
            .unwrap_err()
            .data
            .unwrap()["code"],
        "item_cancellation_unavailable"
    );
    let error = propose(metadata(
        purchase,
        3,
        "rename-cancelled",
        json!([{
            "item_id":discount, "name":"New discount",
        }]),
    ))
    .await
    .unwrap_err();
    assert_eq!(error.data.unwrap()["code"], "item_metadata_cancelled");
    let error = propose(metadata(
        Uuid::from_u128(5),
        1,
        "recategorize-wide-adjustment",
        json!([{
            "item_id":Uuid::from_u128(0x16), "category_id":null,
        }]),
    ))
    .await
    .unwrap_err();
    assert_eq!(
        error.data.unwrap()["code"],
        "item_metadata_category_unavailable"
    );
    assert!(
        propose(metadata(
            purchase,
            3,
            "reject-amount",
            json!([{
                "item_id":meal, "name":"New meal", "amount_yen":1,
            }])
        ))
        .await
        .is_err()
    );

    let (args, preview) = approval(metadata(
        Uuid::from_u128(5),
        1,
        "rename-wide-adjustment",
        json!([{
            "item_id":Uuid::from_u128(0x16), "name":"Other ordered meal",
        }]),
    ))
    .await;
    assert_eq!(preview["changes"][0]["before_yen"], 41);
    assert_eq!(preview["changes"][0]["after_yen"], 41);
    assert_eq!(preview["settlement_before"], preview["settlement_after"]);
    assert_eq!(
        invoke("apply_purchase_correction_proposals", args)
            .await
            .unwrap(),
        preview
    );

    let category_batch = json!({
        "household_id":household_id,
        "idempotency_key":"category-only-batch",
        "corrections":[
            {"purchase_id":purchase,"expected_revision":3,"reason":"Correct category",
             "item_metadata":[{"item_id":meal,"category_id":null}]},
            {"purchase_id":Uuid::from_u128(5),"expected_revision":2,"reason":"Correct category",
             "item_metadata":[{"item_id":Uuid::from_u128(0x16),"category_id":null}]}
        ],
    });
    let proposal_count = async || {
        let mut conn = pool.get().await.unwrap();
        sql_query("SELECT count(*) AS count FROM mcp_purchase_correction_proposals")
            .get_result::<Count>(&mut *conn)
            .await
            .unwrap()
            .count
    };
    let before = proposal_count().await;
    let rejected = propose_batch(&pool, &households, category_batch.as_object().cloned())
        .await
        .unwrap_err();
    assert_eq!(
        rejected.data.unwrap(),
        json!({"code":"item_metadata_category_unavailable","correction_index":1})
    );
    assert_eq!(proposal_count().await, before);

    let request = serde_json::from_value(json!({
        "householdId":crate::encode_relay_uuid("Household", household_id),
        "idempotencyKey":Uuid::from_u128(0x61),
        "reason":"Correct item metadata",
        "corrections":[{
            "purchaseId":crate::encode_relay_uuid("Purchase", purchase),
            "expectedRevision":3,
            "patch":{"itemMetadata":[{"id":crate::encode_relay_uuid("PurchaseItem", meal),
                      "name":"Ordered meal","categoryId":null}]}
        }]
    }))
    .unwrap();
    let prepared = crate::purchase_correction_baseline::bulk_web(&pool, owner, request).await;
    assert_eq!(prepared.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(prepared.into_body(), 4096)
        .await
        .unwrap();
    let prepared: Value = serde_json::from_slice(&body).unwrap();
    let mut args = json!({
        "household_id":household_id,
        "proposal_ids":[prepared["proposals"][0]["proposal_id"]],
    });
    let preview = invoke("preview_purchase_correction_proposals", args.clone())
        .await
        .unwrap();
    assert!(preview["preview_id"].is_string(), "{preview}");
    args["preview_id"] = preview["preview_id"].clone();
    assert_eq!(preview["changes"][0]["before_yen"], 900);
    assert_eq!(preview["changes"][0]["after_yen"], 900);
    assert_eq!(preview["settlement_before"], preview["settlement_after"]);
    let previous = preview["changes"][0]["previous"]["items"]
        .as_array()
        .unwrap();
    let original = previous
        .iter()
        .find(|item| item["item_id"] == json!(meal))
        .unwrap();
    assert_eq!(original["name"], "Meal");
    assert!(original["category_id"].is_string());
    assert_eq!(
        invoke("apply_purchase_correction_proposals", args)
            .await
            .unwrap(),
        preview
    );
    let record = load_purchase_command_result(&pool, household_id, purchase)
        .await
        .unwrap();
    let active = record.items.iter().find(|item| item.id == meal).unwrap();
    assert_eq!(active.name, "Ordered meal");
    assert_eq!(active.category_id, None);
    assert_eq!(
        record.recorded_adjustments[0].cancelled_item_id,
        Some(discount)
    );
    assert_eq!(baseline().await.member_amounts[&owner], 600);
    assert_eq!(baseline().await.member_amounts[&member], 300);
    let report = crate::purchase_audit::execute(
        &pool,
        owner,
        serde_json::from_value(json!({
            "household_id":household_id,"from":"2026-01-01","through":"2026-01-31",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    assert!(report["by_category"].as_array().unwrap().iter().any(|row| {
        row["category_id"].is_null() && row["amount_yen"] == 900 && row["item_count"] == 1
    }));
    let (args, preview) = approval(input(purchase, meal, 4, "remove-final")).await;
    assert_eq!(preview["changes"][0]["after_yen"], 0);
    assert_eq!(
        invoke("apply_purchase_correction_proposals", args)
            .await
            .unwrap(),
        preview
    );
    assert_eq!(baseline().await.total_yen, 0);
    assert!(baseline().await.member_amounts.is_empty());
    let latest = load_purchase_command_result(&pool, household_id, purchase)
        .await
        .unwrap();
    assert_eq!(latest.items.iter().map(|i| i.amount_yen).sum::<i64>(), 800);
    assert_eq!(
        latest
            .recorded_adjustments
            .iter()
            .filter(|a| a.cancelled_item_id.is_some())
            .count(),
        2
    );
    assert!(latest.has_evidence);

    let remaining = sql_query(
        "SELECT count(*) AS count FROM active_purchase_items
        WHERE purchase_id = '00000000-0000-0000-0000-000000000004'",
    )
    .get_result::<Count>(&mut *conn)
    .await
    .unwrap()
    .count;
    assert_eq!(remaining, 0);
    let report = crate::purchase_audit::execute(
        &pool,
        owner,
        serde_json::from_value(json!({
            "household_id":household_id,"from":"2026-01-01","through":"2026-01-31",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        report["totals"],
        json!({"purchase_count":1,"item_count":1,"amount_yen":41,"adjustment_yen":1})
    );
    let evidence_count = sql_query(
        "SELECT count(*) AS count FROM evidence_links
        WHERE item_id = '00000000-0000-0000-0000-000000000015'",
    )
    .get_result::<Count>(&mut *conn)
    .await
    .unwrap()
    .count;
    assert_eq!(evidence_count, 1);
    postgres.terminate().await.unwrap();
}
