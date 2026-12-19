use super::*;
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::{purchase_items, purchases};

#[tokio::test]
async fn preview_and_apply_preserve_revisions_and_reject_mixed_stale_batches() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let actor = Actor {
        household_id: Uuid::from_u128(1),
        member_id: Uuid::from_u128(2),
    };
    let purchase_a = Uuid::from_u128(4);
    let purchase_b = Uuid::from_u128(5);
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES
           ('00000000-0000-0000-0000-000000000001', 'Household'),
           ('00000000-0000-0000-0000-000000000009', 'Other');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
           ('00000000-0000-0000-0000-000000000002', 'owner-subject', 'Owner'),
           ('00000000-0000-0000-0000-000000000003', 'member-subject', 'Member');
         INSERT INTO household_members (household_id, member_id, role) VALUES
           ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER'),
           ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000003','MEMBER'),
           ('00000000-0000-0000-0000-000000000009','00000000-0000-0000-0000-000000000002','OWNER');
         INSERT INTO purchases (id,household_id,occurred_at,merchant,status,revision,allocation_rule_version,created_by,
                                review_status,created_by_kind,confirmed_by_member_id,confirmed_at)
         SELECT p::uuid,'00000000-0000-0000-0000-000000000001','2026-01-01T00:00:00Z','Market','POSTED',1,0,
                '00000000-0000-0000-0000-000000000002','confirmed','agent',
                '00000000-0000-0000-0000-000000000002','2026-01-01T01:00:00Z'
         FROM (VALUES ('00000000-0000-0000-0000-000000000004'),('00000000-0000-0000-0000-000000000005')) AS p(p);
         INSERT INTO purchase_items (id,household_id,purchase_id,name,amount_yen)
         SELECT i::uuid, '00000000-0000-0000-0000-000000000001', p::uuid, 'Item', 900
         FROM (VALUES ('00000000-0000-0000-0000-000000000040','00000000-0000-0000-0000-000000000004'),
                      ('00000000-0000-0000-0000-000000000050','00000000-0000-0000-0000-000000000005')) AS i(i,p);
         INSERT INTO purchase_payers (purchase_id,household_id,kind,member_id)
         SELECT id, household_id, 'MEMBER', '00000000-0000-0000-0000-000000000002' FROM purchases;
         INSERT INTO purchase_item_member_allocations (household_id,purchase_id,item_id,member_id,weight,amount_yen)
         SELECT household_id,purchase_id,id,'00000000-0000-0000-0000-000000000003',1,amount_yen
         FROM purchase_items;",
    )
    .await
    .unwrap();
    drop(conn);

    let record = async |purchase, item, key: String, amount| {
        let member = Uuid::from_u128(3);
        cross_context_postgres::mcp_purchase_correction_proposals::record(
            &pool,
            cross_context_postgres::mcp_purchase_correction_proposals::CorrectionProposalInput {
                household_id: actor.household_id,
                actor_id: actor.member_id,
                purchase_id: purchase,
                expected_revision: 1,
                idempotency_key: key,
                reason: "Correct the receipt amount".to_owned(),
                proposed: json!({
                    "merchant":"Market",
                    "occurredAt":"2026-01-01T02:00:00Z",
                    "datePrecision":"DATE_TIME",
                    "recording":{"payer":{"kind":"MEMBER","memberId":node_id::encode(NodeKind::Member, actor.member_id).as_str()},
                                 "memberAllocations":[{"memberId":node_id::encode(NodeKind::Member, member).as_str(),"weight":1}]},
                    "items":[{"id":node_id::encode(NodeKind::PurchaseItem, item).as_str(),
                              "value":{"name":"Item","amountYen":amount}}]
                }),
                member_ids: vec![member, actor.member_id],
                category_ids: vec![],
                item_ids: vec![item],
            },
        )
        .await
        .unwrap()
    };
    let first = record(purchase_a, Uuid::from_u128(0x40), "first".into(), 1_200).await;
    let duplicate = record(purchase_a, Uuid::from_u128(0x40), "duplicate".into(), 1_300).await;
    let second = record(purchase_b, Uuid::from_u128(0x50), "second".into(), 1_600).await;
    let actor_arg = |id| (id == actor.household_id).then_some(actor.member_id);
    let run_mcp = async |name, fields: Value| {
        mcp(&pool, name, fields.as_object().cloned(), actor_arg)
            .await
            .map(|response| response.structured_content.unwrap())
    };
    let list = run_mcp(LIST, json!({"household_id":actor.household_id,"limit":2}))
        .await
        .unwrap();
    assert_eq!(list["proposals"].as_array().unwrap().len(), 2);
    assert!(list["next_cursor"].is_string());

    let conflict = run_mcp(
        PREVIEW,
        json!({"household_id":actor.household_id,"proposal_ids":[first, duplicate]}),
    )
    .await
    .unwrap();
    assert!(conflict["preview_id"].is_null());
    assert!(
        conflict["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["reason"] == "multiple_proposals")
    );
    assert_eq!(conflict["conflicts"].as_array().unwrap().len(), 2);

    let request = json!({"household_id":actor.household_id,"proposal_ids":[second, first]});
    let preview = run_mcp(PREVIEW, request.clone()).await.unwrap();
    assert!(preview["preview_id"].is_string(), "{preview}");
    assert_eq!(preview["changes"][0]["before_yen"], 900);
    assert_eq!(preview["changes"][0]["after_yen"], 1200);
    assert_ne!(preview["settlement_before"], preview["settlement_after"]);
    let mut spec = request;
    spec["preview_id"] = preview["preview_id"].clone();
    let mut conn = pool.get().await.unwrap();
    let amount = async |purchase| {
        let mut conn = pool.get().await.unwrap();
        purchase_items::table
            .filter(purchase_items::purchase_id.eq(purchase))
            .select(purchase_items::amount_yen)
            .first::<i64>(&mut *conn)
            .await
            .unwrap()
    };
    assert_eq!(amount(purchase_a).await, 900);

    diesel::update(purchases::table.find(purchase_b))
        .set(purchases::revision.eq(2_i64))
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(run_mcp(APPLY, spec).await.is_err());
    assert_eq!(amount(purchase_a).await, 900);
    assert_eq!(amount(purchase_b).await, 900);

    let spec = json!({"household_id":actor.household_id,"proposal_ids":[first]});
    let preview = run_mcp(PREVIEW, spec.clone()).await.unwrap();
    let mut spec = spec;
    spec["preview_id"] = preview["preview_id"].clone();
    assert_eq!(run_mcp(APPLY, spec.clone()).await.unwrap(), preview);
    assert_eq!(amount(purchase_a).await, 1_200);
    assert_eq!(run_mcp(APPLY, spec).await.unwrap(), preview);
    assert!(
        core::preview(
            &pool,
            Actor {
                household_id: Uuid::from_u128(9),
                ..actor
            },
            vec![first],
            replacement
        )
        .await
        .is_err()
    );
    drop(conn);
    postgres.terminate().await.unwrap();
}
