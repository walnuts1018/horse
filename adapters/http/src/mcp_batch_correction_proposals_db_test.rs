use super::*;
use diesel::{ExpressionMethods, QueryDsl, QueryableByName, sql_query, sql_types::BigInt};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::{purchase_items, purchases};

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

#[tokio::test]
async fn proposals_are_atomic_and_replay_after_purchase_changes() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let household_id = Uuid::from_u128(1);
    let member_id = Uuid::from_u128(2);
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES ('00000000-0000-0000-0000-000000000001','Test');
         INSERT INTO members (id, oidc_subject, display_name)
            VALUES ('00000000-0000-0000-0000-000000000002','test-subject','Owner');
         INSERT INTO household_members (household_id, member_id, role)
            VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER');
         INSERT INTO purchases (id, household_id, created_by, occurred_at, merchant, status,
                                allocation_rule_version, review_status, confirmed_by_member_id, confirmed_at)
         SELECT id::uuid, '00000000-0000-0000-0000-000000000001',
                '00000000-0000-0000-0000-000000000002', '2026-01-10T01:00:00Z',
                'Shop', 'POSTED', 0, 'confirmed', '00000000-0000-0000-0000-000000000002',
                '2026-01-10T02:00:00Z'
         FROM (VALUES ('00000000-0000-0000-0000-000000000004'),
                      ('00000000-0000-0000-0000-000000000005')) AS v(id);
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
         SELECT item::uuid, '00000000-0000-0000-0000-000000000001', purchase::uuid, 'Item', 900
         FROM (VALUES ('00000000-0000-0000-0000-000000000014','00000000-0000-0000-0000-000000000004'),
                      ('00000000-0000-0000-0000-000000000015','00000000-0000-0000-0000-000000000005'))
            AS v(item,purchase);
         INSERT INTO purchase_payers(purchase_id, household_id, kind)
         SELECT id, household_id, 'SHARED' FROM purchases;",
    ).await.unwrap();
    let households = [HouseholdContext {
        household_id,
        actor_id: member_id,
        name: "Test".into(),
    }];
    let corrections = |purchase, item| {
        json!({
            "purchase_id":Uuid::from_u128(purchase),
            "expected_revision":1,
            "payer":{"kind":"shared"},
            "items":[{"item_id":Uuid::from_u128(item),"name":"Item","amount_yen":1000}],
            "reason":"Receipt amount",
        })
    };
    let mut input = json!({
        "household_id":household_id,
        "idempotency_key":"receipt-amount-batch",
        "corrections":[corrections(4,0x14),corrections(5,0x15)],
    });
    let send =
        async |value: &Value| propose_batch(&pool, &households, value.as_object().cloned()).await;
    input["corrections"][1]["items"][0]["category_id"] = json!(Uuid::from_u128(70));
    let error = send(&input).await.unwrap_err();
    assert_eq!(error.data.unwrap()["correction_index"], 1);
    let count = sql_query("SELECT count(*) AS count FROM mcp_purchase_correction_proposals")
        .get_result::<Count>(&mut *conn)
        .await
        .unwrap()
        .count;
    assert_eq!(count, 0);

    input["corrections"][1]["items"][0]
        .as_object_mut()
        .unwrap()
        .remove("category_id");
    conn.batch_execute(
        "INSERT INTO recorded_purchase_adjustments (
             id, operation_id, household_id, purchase_id, occurred_at, payer_kind,
             amount_delta_yen, reason, created_by)
         SELECT adjustment::uuid, adjustment::uuid, p.household_id, p.id, p.occurred_at,
                'SHARED', delta, 'synthesized history', p.created_by
         FROM purchases p CROSS JOIN
            (VALUES ('00000000-0000-0000-0000-000000000060',100),
                    ('00000000-0000-0000-0000-000000000061',-100)) AS a(adjustment, delta)
         WHERE p.id = '00000000-0000-0000-0000-000000000005';",
    )
    .await
    .unwrap();
    let error = send(&input).await.unwrap_err();
    assert_eq!(
        error.data.unwrap(),
        json!({"code":"recorded_adjustments","correction_index":1})
    );
    let count = sql_query("SELECT count(*) AS count FROM mcp_purchase_correction_proposals")
        .get_result::<Count>(&mut *conn)
        .await
        .unwrap()
        .count;
    assert_eq!(count, 0);
    conn.batch_execute("DELETE FROM recorded_purchase_adjustments")
        .await
        .unwrap();
    let result = send(&input).await.unwrap().structured_content.unwrap();
    assert_eq!(result["proposals"].as_array().unwrap().len(), 2);
    assert_eq!(result["applied"], false);
    let amount = purchase_items::table
        .find(Uuid::from_u128(0x14))
        .select(purchase_items::amount_yen)
        .first::<i64>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(amount, 900);
    diesel::update(purchases::table.find(Uuid::from_u128(4)))
        .set(purchases::revision.eq(2_i64))
        .execute(&mut *conn)
        .await
        .unwrap();
    assert_eq!(
        send(&input).await.unwrap().structured_content.unwrap(),
        result
    );
    input["corrections"][0]["reason"] = json!("Different replacement");
    assert!(send(&input).await.is_err());
    let adjusted_purchase = Uuid::from_u128(5);
    let other = Uuid::from_u128(3);
    conn.batch_execute(
        "INSERT INTO members (id, oidc_subject, display_name)
         VALUES ('00000000-0000-0000-0000-000000000003', 'other', 'Other');
         INSERT INTO household_members (household_id, member_id, role)
         SELECT id, '00000000-0000-0000-0000-000000000003', 'MEMBER' FROM households;
         INSERT INTO purchase_item_member_allocations
             (household_id, purchase_id, item_id, member_id, weight, amount_yen)
         SELECT household_id, purchase_id, id, '00000000-0000-0000-0000-000000000002', 1, amount_yen
         FROM purchase_items WHERE purchase_id = '00000000-0000-0000-0000-000000000005';
         INSERT INTO recorded_purchase_adjustments (
             id, operation_id, household_id, purchase_id, occurred_at, payer_kind,
             amount_delta_yen, reason, created_by)
         SELECT adjustment::uuid, '00000000-0000-0000-0000-000000000062',
                p.household_id, p.id, p.occurred_at, 'SHARED', delta, 'Correct burden', p.created_by
         FROM purchases p CROSS JOIN
             (VALUES ('00000000-0000-0000-0000-000000000060',-100),
                     ('00000000-0000-0000-0000-000000000061',100)) AS a(adjustment, delta)
         WHERE p.id = '00000000-0000-0000-0000-000000000005';
         INSERT INTO recorded_purchase_adjustment_member_deltas
             (household_id, adjustment_id, member_id, amount_delta_yen)
         SELECT household_id, id,
                CASE WHEN amount_delta_yen < 0 THEN created_by
                     ELSE '00000000-0000-0000-0000-000000000003'::uuid END,
                amount_delta_yen
         FROM recorded_purchase_adjustments;",
    )
    .await
    .unwrap();

    use cross_context_postgres::{
        recorded_purchase_adjustment::read_recorded_purchase_baseline,
        selective_purchase_correction::editable_purchase,
    };
    let editable = editable_purchase(&pool, member_id, adjusted_purchase)
        .await
        .unwrap()
        .unwrap();
    assert!(editable.time_only);
    let baseline = async || {
        read_recorded_purchase_baseline(&pool, member_id, adjusted_purchase)
            .await
            .unwrap()
    };
    let before = baseline().await;
    assert_eq!(before.member_amounts[&member_id], 800);
    assert_eq!(before.member_amounts[&other], 100);

    let direct = json!({
        "household_id":household_id,
        "corrections":[{
            "purchase_id":adjusted_purchase,"expected_revision":1,
            "occurred_at":"2026-01-09T16:00:00Z"
        }]
    });
    let redirected =
        super::super::timestamp_corrections::run(&pool, &households, direct.as_object().cloned())
            .await
            .unwrap_err();
    assert!(redirected.message.contains("time_only"));

    let mut time_input = json!({
        "household_id":household_id,
        "idempotency_key":"correct-time-only",
        "corrections":[{
            "purchase_id":adjusted_purchase,"expected_revision":1,
            "time_only":true,"occurred_at":"2026-01-10T15:00:00Z",
            "reason":"Receipt time"
        }]
    });
    let error = send(&time_input).await.unwrap_err();
    assert_eq!(
        error.data.unwrap(),
        json!({"code":"replacement_date","correction_index":0})
    );

    // 前のUTC日でも、JSTの会計日が変わらなければ同じ日に計上される。
    time_input["corrections"][0]["occurred_at"] = json!("2026-01-09T16:00:00Z");
    let response = send(&time_input).await.unwrap().structured_content.unwrap();
    let proposal = &response["proposals"][0]["proposal_id"];
    assert!(proposal.is_string());
    let invoke = async |name, input: Value| {
        crate::purchase_correction_approvals::mcp(&pool, name, input.as_object().cloned(), |id| {
            (id == household_id).then_some(member_id)
        })
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let mut approval = json!({"household_id":household_id,"proposal_ids":[proposal]});
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert!(preview["preview_id"].is_string(), "{preview}");
    assert_eq!(preview["changes"][0]["before_yen"], 900);
    assert_eq!(preview["changes"][0]["after_yen"], 900);
    assert_eq!(preview["settlement_before"], preview["settlement_after"]);
    approval["preview_id"] = preview["preview_id"].clone();
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval).await,
        preview
    );
    assert_eq!(
        send(&time_input).await.unwrap().structured_content.unwrap(),
        response
    );
    let actual_time = purchases::table
        .find(adjusted_purchase)
        .select(purchases::occurred_at)
        .first::<chrono::DateTime<chrono::Utc>>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(actual_time.to_rfc3339(), "2026-01-09T16:00:00+00:00");
    let after = baseline().await;
    assert_eq!(after.revision, before.revision + 1);
    assert_eq!(after.member_amounts, before.member_amounts);

    let burden = |revision, key| {
        json!({
            "household_id":household_id,"idempotency_key":key,
            "corrections":[{
                "purchase_id":adjusted_purchase,"expected_revision":revision,
                "burden_only":true,"member_allocations":[{"member_id":other,"weight":1}],
                "reason":"Correct total burden"
            }]
        })
    };
    let propose_burden = async |input: &Value| {
        let response = send(input).await.unwrap().structured_content.unwrap();
        assert_eq!(response["applied"], false);
        json!({"household_id":household_id,"proposal_ids":[response["proposals"][0]["proposal_id"]]})
    };
    let proposal = propose_burden(&burden(after.revision, "old-burden")).await;
    let mut approval = proposal.clone();
    let preview = invoke("preview_purchase_correction_proposals", proposal).await;
    assert_ne!(preview["settlement_before"], preview["settlement_after"]);
    assert_eq!(
        preview["changes"][0]["proposed"]["effectiveBurdenChanges"],
        json!([
            {"memberId":member_id,"displayName":"Owner","beforeYen":800,"afterYen":0},
            {"memberId":other,"displayName":"Other","beforeYen":100,"afterYen":900}
        ])
    );
    assert_eq!(preview["changes"][0]["before_yen"], 900);
    assert_eq!(preview["changes"][0]["after_yen"], 900);
    assert_eq!(baseline().await.member_amounts, after.member_amounts);
    approval["preview_id"] = preview["preview_id"].clone();

    diesel::update(purchases::table.find(adjusted_purchase))
        .set(purchases::revision.eq(after.revision + 1))
        .execute(&mut *conn)
        .await
        .unwrap();
    let stale = crate::purchase_correction_approvals::mcp(
        &pool,
        "apply_purchase_correction_proposals",
        approval.as_object().cloned(),
        |id| (id == household_id).then_some(member_id),
    )
    .await;
    assert!(stale.is_err());
    assert_eq!(baseline().await.member_amounts, after.member_amounts);

    let mut approval = propose_burden(&burden(after.revision + 1, "current-burden")).await;
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert!(preview["preview_id"].is_string(), "{preview}");
    approval["preview_id"] = preview["preview_id"].clone();
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval.clone()).await,
        preview
    );
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval).await,
        preview
    );
    let corrected = baseline().await;
    assert_eq!(corrected.total_yen, 900);
    assert_eq!(before.total_yen, corrected.total_yen);
    assert_eq!(
        corrected.member_amounts,
        std::collections::BTreeMap::from([(other, 900)])
    );
    let listed = cross_context_postgres::purchase_command_result::load_purchase_command_results(
        &pool,
        &[household_id],
        &[adjusted_purchase],
    )
    .await
    .unwrap();
    let [purchase] = listed.as_slice() else {
        panic!("expected one adjusted purchase in the read projection");
    };
    assert_eq!(purchase.total_yen, 900);
    assert_eq!(purchase.items[0].member_allocations[0].member_id, member_id);
    assert_eq!(purchase.items[0].member_allocations[0].amount_yen, 900);
    let effective = purchase.effective_settlement.as_ref().unwrap();
    assert_eq!(effective.total_yen, corrected.total_yen);
    assert_eq!(effective.payer, corrected.payer);
    assert_eq!(effective.member_amounts, corrected.member_amounts);
    let history = sql_query("SELECT count(*) AS count FROM recorded_purchase_adjustments")
        .get_result::<Count>(&mut *conn)
        .await
        .unwrap()
        .count;
    assert_eq!(history, 4);

    let normal = Uuid::from_u128(4);
    let actor = ProposalActor {
        household_id,
        member_id,
    };
    let normal_id = encode(NodeKind::Purchase, normal);
    let adjusted_id = encode(NodeKind::Purchase, adjusted_purchase);
    let shared = send(&json!({
        "household_id":household_id,"idempotency_key":"shared-time-idea",
        "corrections":[{
            "purchase_id":normal,"expected_revision":2,"time_only":true,
            "occurred_at":"2026-01-10T02:00:00Z","reason":"Check receipt"
        }]
    }))
    .await
    .unwrap()
    .structured_content
    .unwrap();
    let input = serde_json::from_value(json!({
        "householdId": encode(NodeKind::Household, household_id).as_str(),
        "idempotencyKey": Uuid::from_u128(0x71),
        "reason": "Receipt times",
        "corrections": [
            {"purchaseId": normal_id.as_str(), "expectedRevision": 2,
             "occurredAt": "2026-01-10T04:15:21Z"},
            {"purchaseId": adjusted_id.as_str(), "expectedRevision": corrected.revision,
             "occurredAt": "2026-01-10T05:32:19Z"}
        ]
    }))
    .unwrap();
    let response = web_times(&pool, actor, input).await;
    assert_eq!(response.status(), StatusCode::OK);
    let payload = axum::body::to_bytes(response.into_body(), 16_384)
        .await
        .unwrap();
    let prepared: Value = serde_json::from_slice(&payload).unwrap();
    let ids = [
        &prepared["proposals"][0]["proposal_id"],
        &prepared["proposals"][1]["proposal_id"],
    ];
    let visible = invoke(
        "list_purchase_correction_proposals",
        json!({"household_id": household_id}),
    )
    .await;
    let proposals = visible["proposals"].as_array().unwrap();
    assert!(proposals.iter().any(|row| {
        row["id"] == shared["proposals"][0]["proposal_id"] && row["status"] == "pending"
    }));
    assert!(!proposals.iter().any(|row| ids.contains(&&row["id"])));

    let mut approval = json!({"household_id":household_id,"proposal_ids":ids});
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert_eq!(preview["changes"].as_array().unwrap().len(), 2);
    assert_eq!(preview["settlement_before"], preview["settlement_after"]);
    assert_eq!(baseline().await.revision, corrected.revision);
    approval["preview_id"] = preview["preview_id"].clone();
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval).await,
        preview
    );
    let corrected_time = purchases::table
        .find(adjusted_purchase)
        .select(purchases::occurred_at)
        .first::<chrono::DateTime<chrono::Utc>>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(corrected_time.to_rfc3339(), "2026-01-10T05:32:19+00:00");
    assert_eq!(baseline().await.member_amounts, corrected.member_amounts);

    let updated = baseline().await;
    let request = |id, expected_revision, occurred_at: &str| {
        serde_json::from_value(json!({
            "householdId": encode(NodeKind::Household, household_id).as_str(),
            "idempotencyKey": Uuid::from_u128(id),
            "reason": "Check receipt",
            "corrections": [{
                "purchaseId": adjusted_id.as_str(),
                "expectedRevision": expected_revision,
                "occurredAt": occurred_at,
            }]
        }))
        .unwrap()
    };
    let wrong_day = web_times(
        &pool,
        actor,
        request(0x72, updated.revision, "2026-01-11T05:32:19Z"),
    )
    .await;
    assert_eq!(wrong_day.status(), StatusCode::BAD_REQUEST);
    let body = axum::body::to_bytes(wrong_day.into_body(), 4096)
        .await
        .unwrap();
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["code"], "replacement_date");
    assert_eq!(error["correctionIndex"], 0);

    let stale = web_times(
        &pool,
        actor,
        request(0x73, corrected.revision, "2026-01-10T06:32:19Z"),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let body = axum::body::to_bytes(stale.into_body(), 4096).await.unwrap();
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["code"], "correction_conflict");

    let (normal_revision, previous_merchant) = purchases::table
        .find(normal)
        .select((purchases::revision, purchases::merchant))
        .first::<(i64, String)>(&mut *conn)
        .await
        .unwrap();
    let normal_item = Uuid::from_u128(0x14);
    let bulk = |id, revision| {
        serde_json::from_value(json!({
            "householdId": encode(NodeKind::Household, household_id).as_str(),
            "idempotencyKey": Uuid::from_u128(id),
            "reason": "Check both receipts",
            "corrections": [
                {
                    "purchaseId": normal_id.as_str(),
                    "expectedRevision": normal_revision,
                    "patch": {"merchant": "Updated shop", "items": [{
                        "id": encode(NodeKind::PurchaseItem, normal_item).as_str(),
                        "name": "Updated item"
                    }]}
                },
                {
                    "purchaseId": adjusted_id.as_str(),
                    "expectedRevision": revision,
                    "patch": {"occurredAt": "2026-01-10T06:32:19Z"}
                }
            ]
        }))
        .unwrap()
    };
    let proposal_count = || async {
        let mut conn = pool.get().await.unwrap();
        sql_query("SELECT count(*) AS count FROM mcp_purchase_correction_proposals")
            .get_result::<Count>(&mut *conn)
            .await
            .unwrap()
            .count
    };
    let prior_count = proposal_count().await;
    let stale_batch = crate::purchase_correction_baseline::bulk_web(
        &pool,
        member_id,
        bulk(0x81, corrected.revision),
    )
    .await;
    assert_eq!(stale_batch.status(), StatusCode::CONFLICT);
    assert_eq!(proposal_count().await, prior_count);
    let prepared = crate::purchase_correction_baseline::bulk_web(
        &pool,
        member_id,
        bulk(0x82, updated.revision),
    )
    .await;
    assert_eq!(prepared.status(), StatusCode::OK);
    let body = axum::body::to_bytes(prepared.into_body(), 8192)
        .await
        .unwrap();
    let prepared: Value = serde_json::from_slice(&body).unwrap();
    let ids = [
        &prepared["proposals"][0]["proposal_id"],
        &prepared["proposals"][1]["proposal_id"],
    ];
    let merchant = purchases::table
        .find(normal)
        .select(purchases::merchant)
        .first::<String>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(merchant, previous_merchant);
    let mut approval = json!({"household_id": household_id, "proposal_ids": ids});
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert_eq!(preview["changes"].as_array().unwrap().len(), 2);
    assert_eq!(preview["settlement_before"], preview["settlement_after"]);
    approval["preview_id"] = preview["preview_id"].clone();
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval).await,
        preview
    );
    assert_eq!(
        purchases::table
            .find(normal)
            .select(purchases::merchant)
            .first::<String>(&mut *conn)
            .await
            .unwrap(),
        "Updated shop"
    );
    assert_eq!(
        purchase_items::table
            .filter(purchase_items::id.eq(normal_item))
            .select(purchase_items::name)
            .first::<String>(&mut *conn)
            .await
            .unwrap(),
        "Updated item"
    );
    let final_baseline = baseline().await;
    assert_eq!(final_baseline.member_amounts, updated.member_amounts);

    use horse_postgres_common::schema::public::purchase_item_member_allocations as allocations;
    let old_amount = purchase_items::table
        .find(normal_item)
        .select(purchase_items::amount_yen)
        .first::<i64>(&mut *conn)
        .await
        .unwrap();
    diesel::insert_into(allocations::table)
        .values((
            allocations::household_id.eq(household_id),
            allocations::purchase_id.eq(normal),
            allocations::item_id.eq(normal_item),
            allocations::member_id.eq(member_id),
            allocations::weight.eq(1),
            allocations::amount_yen.eq(old_amount),
        ))
        .on_conflict_do_nothing()
        .execute(&mut *conn)
        .await
        .unwrap();
    let item_before = load_purchase_command_result(&pool, household_id, normal)
        .await
        .unwrap();
    assert_eq!(item_before.items.len(), 1);
    let existing = &item_before.items[0];
    let original_total = item_before.total_yen;
    let existing_weights = existing
        .member_allocations
        .iter()
        .map(|share| {
            json!({
                "member_id":share.member_id, "weight":share.weight
            })
        })
        .collect::<Vec<_>>();
    let draft = serde_json::from_value(json!({
        "payer":{"kind":"shared"},
        "items":[
            {"item_id":existing.id,"name":existing.name,"amount_yen":existing.amount_yen,
             "quantity":{"numerator":2,"denominator":1,"unit":"個"},
             "printed_unit_price":{"amount_yen":380,"basis":{"numerator":1,"denominator":1,"unit":"個"}},
             "member_allocations":existing_weights},
            {"name":"Added receipt item","amount_yen":50,
             "member_allocations":[{"member_id":member_id,"weight":1}]}
        ]
    })).unwrap();
    let draft = prepare_web_item_replacement(
        &pool,
        draft,
        &item_before,
        member_id,
        "Missing receipt item".into(),
        "web-item-fixture".into(),
    )
    .await
    .unwrap();
    let proposal_id = record(&pool, draft).await.unwrap();
    let visible = invoke(
        "list_purchase_correction_proposals",
        json!({"household_id":household_id}),
    )
    .await;
    assert!(
        !visible["proposals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == json!(proposal_id))
    );
    let mut approval = json!({"household_id":household_id,"proposal_ids":[proposal_id]});
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert_eq!(preview["changes"][0]["before_yen"], original_total);
    assert_eq!(preview["changes"][0]["after_yen"], original_total + 50);
    let staged = load_purchase_command_result(&pool, household_id, normal)
        .await
        .unwrap();
    assert_eq!(staged.revision, item_before.revision);
    assert_eq!(staged.items.len(), 1);
    approval["preview_id"] = preview["preview_id"].clone();
    invoke("apply_purchase_correction_proposals", approval).await;
    let saved = load_purchase_command_result(&pool, household_id, normal)
        .await
        .unwrap();
    assert_eq!(saved.total_yen, original_total + 50);
    assert_eq!(saved.items.len(), 2);
    let saved_existing = saved
        .items
        .iter()
        .find(|item| item.id == existing.id)
        .unwrap();
    assert_eq!(saved_existing.quantity_numerator, Some(2));
    assert_eq!(saved_existing.printed_unit_price_yen, Some(380));
    assert_eq!(saved_existing.amount_yen, existing.amount_yen);
    assert_eq!(
        saved_existing.member_allocations,
        existing.member_allocations
    );

    let date_revision = purchases::table
        .find(normal)
        .select(purchases::revision)
        .first::<i64>(&mut *conn)
        .await
        .unwrap();
    let date_correction = |key, revision, day| {
        json!({
            "household_id":household_id,
            "idempotency_key":key,
            "corrections":[{
                "purchase_id":normal,
                "expected_revision":revision,
                "time_only":true,
                "occurred_on":day,
                "reason":"Receipt date",
            }],
        })
    };
    let future = send(&date_correction("date-future", date_revision, "2099-01-01"))
        .await
        .unwrap_err();
    assert_eq!(future.data.unwrap()["code"], "future_time");
    let web_future_day = serde_json::from_value(json!({
        "householdId": encode(NodeKind::Household, household_id).as_str(),
        "idempotencyKey": Uuid::from_u128(0x85),
        "reason": "Correct time",
        "corrections": [{
            "purchaseId": normal_id.as_str(),
            "expectedRevision": date_revision,
            "occurredAt": "2026-02-03T02:00:00Z",
        }]
    }))
    .unwrap();
    let web_wrong_day = web_times(&pool, actor, web_future_day).await;
    assert_eq!(web_wrong_day.status(), StatusCode::BAD_REQUEST);
    let body = axum::body::to_bytes(web_wrong_day.into_body(), 4096)
        .await
        .unwrap();
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["code"], "replacement_date");
    let date = send(&date_correction("date-moved", date_revision, "2026-02-03"))
        .await
        .unwrap()
        .structured_content
        .unwrap();
    let mut approval = json!({
        "household_id":household_id,
        "proposal_ids":[date["proposals"][0]["proposal_id"]],
    });
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert!(preview["preview_id"].is_string(), "{preview}");
    assert_eq!(
        preview["changes"][0]["after_occurred_at"],
        "2026-02-02T15:00:00Z"
    );
    assert_eq!(
        preview["changes"][0]["before_yen"],
        preview["changes"][0]["after_yen"]
    );
    assert_eq!(preview["settlement_before"], preview["settlement_after"]);
    approval["preview_id"] = preview["preview_id"].clone();
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval).await,
        preview
    );
    let (date, precision) = purchases::table
        .find(normal)
        .select((purchases::occurred_at, purchases::date_precision))
        .first::<(chrono::DateTime<chrono::Utc>, String)>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(date.to_rfc3339(), "2026-02-02T15:00:00+00:00");
    assert_eq!(precision, "DATE_ONLY");

    sql_query(
        "INSERT INTO accounting_periods (household_id, period_start, status, closed_by, closed_at)
         VALUES ($1, '2026-01-01', 'CLOSED', $2, NOW())
         ON CONFLICT (household_id, period_start) DO UPDATE
         SET status = EXCLUDED.status, closed_by = EXCLUDED.closed_by, closed_at = EXCLUDED.closed_at",
    )
    .bind::<diesel::sql_types::Uuid, _>(household_id)
    .bind::<diesel::sql_types::Uuid, _>(member_id)
    .execute(&mut *conn)
    .await
    .unwrap();
    use cross_context_postgres::settlement_query::live_outstanding;
    let as_of = chrono::Utc::now();
    let frozen_settlement = live_outstanding(&mut conn, household_id, as_of)
        .await
        .unwrap();
    let proposal_count = async |conn: &mut horse_postgres_common::AsyncPgConnection| {
        sql_query("SELECT count(*) AS count FROM mcp_purchase_correction_proposals")
            .get_result::<Count>(conn)
            .await
            .unwrap()
            .count
    };
    let proposed_before = proposal_count(&mut conn).await;
    let frozen_time = purchases::table
        .find(adjusted_purchase)
        .select(purchases::occurred_at)
        .first::<chrono::DateTime<chrono::Utc>>(&mut *conn)
        .await
        .unwrap();
    let closed = web_times(
        &pool,
        actor,
        request(0x74, final_baseline.revision, "2026-01-10T07:32:19Z"),
    )
    .await;
    assert_eq!(closed.status(), StatusCode::CONFLICT);
    let body = axum::body::to_bytes(closed.into_body(), 4096)
        .await
        .unwrap();
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["code"], "closed_period");
    assert_eq!(error["correctionIndex"], 0);
    let frozen_destination = send(&date_correction(
        "closed-destination",
        date_revision + 1,
        "2026-01-20",
    ))
    .await
    .unwrap_err();
    assert_eq!(frozen_destination.data.unwrap()["code"], "closed_period");
    let closed_mcp = send(&json!({
        "household_id":household_id,"idempotency_key":"closed-time-only",
        "corrections":[{
            "purchase_id":adjusted_purchase,"expected_revision":final_baseline.revision,
            "time_only":true,"occurred_at":"2026-01-10T07:32:19Z","reason":"Check receipt"
        }]
    }))
    .await
    .unwrap_err();
    assert_eq!(
        closed_mcp.data.unwrap(),
        json!({"code":"closed_period","correction_index":0})
    );
    assert_eq!(proposal_count(&mut conn).await, proposed_before);
    assert_eq!(
        purchases::table
            .find(adjusted_purchase)
            .select((purchases::revision, purchases::occurred_at))
            .first::<(i64, chrono::DateTime<chrono::Utc>)>(&mut *conn)
            .await
            .unwrap(),
        (final_baseline.revision, frozen_time)
    );
    assert_eq!(
        live_outstanding(&mut conn, household_id, as_of)
            .await
            .unwrap(),
        frozen_settlement
    );
    let before = baseline().await;
    let replacement_total = before.total_yen + 125;
    let adjustment = send(&json!({
        "household_id":household_id,"idempotency_key":"record-effective-amount-and-payer",
        "corrections":[{
            "purchase_id":adjusted_purchase,"expected_revision":before.revision,
            "effective_adjustment":true,"replacement_total_yen":replacement_total,
            "payer":{"kind":"member","member_id":other},
            "reason":"Correct the recorded total and payer",
        }]
    }))
    .await
    .unwrap()
    .structured_content
    .unwrap();
    assert_eq!(adjustment["applied"], false);
    let mut approval = json!({
        "household_id":household_id,"proposal_ids":[adjustment["proposals"][0]["proposal_id"]],
    });
    let preview = invoke("preview_purchase_correction_proposals", approval.clone()).await;
    assert!(preview["preview_id"].is_string(), "{preview}");
    assert_eq!(preview["changes"][0]["before_yen"], before.total_yen);
    assert_eq!(preview["changes"][0]["after_yen"], replacement_total);
    assert_eq!(
        preview["changes"][0]["proposed"]["effectivePayerBefore"],
        json!({"kind":"SHARED"})
    );
    assert_eq!(
        preview["changes"][0]["proposed"]["effectivePayerAfter"],
        json!({"kind":"MEMBER","memberId":other,"displayName":"Other"})
    );
    assert_ne!(preview["settlement_before"], preview["settlement_after"]);
    assert_eq!(baseline().await.revision, before.revision);
    approval["preview_id"] = preview["preview_id"].clone();
    assert_eq!(
        invoke("apply_purchase_correction_proposals", approval).await,
        preview
    );

    let after_adjustment = baseline().await;
    assert_eq!(after_adjustment.revision, before.revision + 1);
    assert_eq!(after_adjustment.total_yen, replacement_total);
    assert_eq!(
        after_adjustment.payer,
        bookkeeping_domain::purchase_payer::PurchasePayer::Member(other)
    );
    assert_eq!(
        after_adjustment.member_amounts,
        std::collections::BTreeMap::from([(other, replacement_total)])
    );
    let unchanged_item_amount = purchase_items::table
        .find(Uuid::from_u128(0x15))
        .select(purchase_items::amount_yen)
        .first::<i64>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(unchanged_item_amount, 900);
    let count = sql_query(
        "SELECT count(*) AS count FROM recorded_purchase_adjustments WHERE purchase_id = $1",
    )
    .bind::<diesel::sql_types::Uuid, _>(adjusted_purchase)
    .get_result::<Count>(&mut *conn)
    .await
    .unwrap()
    .count;
    assert_eq!(count, history + 2);

    drop(conn);
    postgres.terminate().await.unwrap();
}
