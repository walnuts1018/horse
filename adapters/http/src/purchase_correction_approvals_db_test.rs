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
    let previous = record(purchase_a, Uuid::from_u128(0x40), "first".into(), 1_300).await;
    let first = record(purchase_a, Uuid::from_u128(0x40), "duplicate".into(), 1_200).await;
    assert_eq!(
        record(purchase_a, Uuid::from_u128(0x40), "first".into(), 1_300).await,
        previous
    );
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
        json!({"household_id":actor.household_id,"proposal_ids":[first, previous]}),
    )
    .await
    .unwrap();
    assert!(conflict["preview_id"].is_null());
    assert_eq!(conflict["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(conflict["conflicts"][0]["proposal_id"], json!(previous));
    assert_eq!(conflict["conflicts"][0]["reason"], "superseded");

    let withdrawal = |proposal, base_revision, current_revision, confirmed| {
        json!({
            "household_id":actor.household_id,"proposal_id":proposal,
            "expected_base_revision":base_revision,"expected_current_revision":current_revision,
            "confirmed":confirmed,
        })
    };
    let mut conn = pool.get().await.unwrap();
    let as_of = chrono::Utc::now();
    use cross_context_postgres::settlement_query::live_outstanding;
    let settlement_before_withdrawal = live_outstanding(&mut conn, actor.household_id, as_of)
        .await
        .unwrap();
    let stale = run_mcp(WITHDRAW, withdrawal(previous, 1, 2, true))
        .await
        .unwrap_err();
    assert_eq!(stale.data.unwrap()["code"], "WITHDRAW_CONFLICT");
    let request = withdrawal(previous, 1, 1, true);
    let withdrawn = run_mcp(WITHDRAW, request.clone()).await.unwrap();
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["proposal_id"], json!(previous));
    assert_eq!(run_mcp(WITHDRAW, request).await.unwrap(), withdrawn);

    let remaining = run_mcp(LIST, json!({"household_id":actor.household_id}))
        .await
        .unwrap();
    let active = remaining["proposals"].as_array().unwrap();
    assert_eq!(active.len(), 2);
    let replacement_row = active
        .iter()
        .find(|row| row["id"] == json!(first))
        .unwrap();
    assert_eq!(replacement_row["status"], "pending");
    assert_eq!(replacement_row["current_revision"], 1);
    assert_eq!(
        live_outstanding(&mut conn, actor.household_id, as_of)
            .await
            .unwrap(),
        settlement_before_withdrawal
    );

    let obsolete = run_mcp(
        PREVIEW,
        json!({"household_id":actor.household_id,"proposal_ids":[previous]}),
    )
    .await
    .unwrap();
    assert!(obsolete["preview_id"].is_null());
    assert_eq!(obsolete["conflicts"][0]["reason"], "withdrawn");

    let request = json!({"household_id":actor.household_id,"proposal_ids":[second, first]});
    let preview = run_mcp(PREVIEW, request.clone()).await.unwrap();
    assert!(preview["preview_id"].is_string(), "{preview}");
    assert_eq!(preview["changes"][0]["before_yen"], 900);
    assert_eq!(preview["changes"][0]["after_yen"], 1200);
    assert_ne!(preview["settlement_before"], preview["settlement_after"]);
    let mut spec = request;
    spec["preview_id"] = preview["preview_id"].clone();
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

    let mut foreign = withdrawal(second, 1, 2, true);
    foreign["household_id"] = json!(Uuid::from_u128(9));
    let other_household = mcp(&pool, WITHDRAW, foreign.as_object().cloned(), |id| {
        (id == Uuid::from_u128(9)).then_some(actor.member_id)
    })
    .await
    .unwrap_err();
    assert_eq!(other_household.data.unwrap()["code"], "UNAVAILABLE");
    assert!(
        run_mcp(WITHDRAW, withdrawal(first, 1, 2, true))
            .await
            .is_err()
    );
    assert!(
        run_mcp(WITHDRAW, withdrawal(second, 1, 2, false))
            .await
            .is_err()
    );
    let stale = run_mcp(WITHDRAW, withdrawal(second, 1, 1, true))
        .await
        .unwrap_err();
    assert_eq!(stale.data.unwrap()["code"], "WITHDRAW_CONFLICT");

    conn.batch_execute(
        "INSERT INTO recorded_purchase_adjustments
          (id, operation_id, household_id, purchase_id, occurred_at, payer_kind,
           amount_delta_yen, reason, created_by)
         SELECT a.id::uuid, '00000000-0000-0000-0000-000000000060', p.household_id, p.id,
           p.occurred_at, 'SHARED', a.amount, 'Keep adjustment history', p.created_by
         FROM purchases p CROSS JOIN
           (VALUES ('00000000-0000-0000-0000-000000000061', -100),
                   ('00000000-0000-0000-0000-000000000062', 100)) a(id, amount)
         WHERE p.id = '00000000-0000-0000-0000-000000000005';
         INSERT INTO recorded_purchase_adjustment_member_deltas
           (household_id, adjustment_id, member_id, amount_delta_yen)
         SELECT household_id, id, '00000000-0000-0000-0000-000000000003', amount_delta_yen
         FROM recorded_purchase_adjustments;",
    )
    .await
    .unwrap();
    let before = live_outstanding(&mut conn, actor.household_id, as_of)
        .await
        .unwrap();
    let stale_withdrawal = withdrawal(second, 1, 2, true);
    let withdrawn = run_mcp(WITHDRAW, stale_withdrawal.clone()).await.unwrap();
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["proposal_id"], json!(second));
    assert_eq!(
        run_mcp(WITHDRAW, stale_withdrawal).await.unwrap(),
        withdrawn
    );

    let current = cross_context_postgres::mcp_purchase_correction_proposals::record(
        &pool,
        cross_context_postgres::mcp_purchase_correction_proposals::CorrectionProposalInput {
            household_id: actor.household_id,
            actor_id: actor.member_id,
            purchase_id: purchase_b,
            expected_revision: 2,
            idempotency_key: "withdraw-previewed-time".to_owned(),
            reason: "Check the receipt".to_owned(),
            proposed: json!({"mcpTimePatch":{"occurredAt":"2026-01-01T02:20:00Z"}}),
            member_ids: vec![],
            category_ids: vec![],
            item_ids: vec![],
        },
    )
    .await
    .unwrap();
    let mut approval = json!({"household_id":actor.household_id,"proposal_ids":[current]});
    let preview = run_mcp(PREVIEW, approval.clone()).await.unwrap();
    assert!(preview["preview_id"].is_string(), "{preview}");
    approval["preview_id"] = preview["preview_id"].clone();
    let response = run_mcp(WITHDRAW, withdrawal(current, 2, 2, true))
        .await
        .unwrap();
    assert_eq!(response["status"], "withdrawn");
    assert!(run_mcp(APPLY, approval).await.is_err());
    let obsolete = run_mcp(
        PREVIEW,
        json!({"household_id":actor.household_id,"proposal_ids":[current]}),
    )
    .await
    .unwrap();
    assert!(obsolete["preview_id"].is_null());
    assert_eq!(obsolete["conflicts"][0]["reason"], "withdrawn");
    let remaining = run_mcp(LIST, json!({"household_id":actor.household_id}))
        .await
        .unwrap();
    assert!(
        remaining["proposals"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != json!(second) && row["id"] != json!(current))
    );
    #[derive(diesel::QueryableByName)]
    struct Audit {
        #[diesel(sql_type = diesel::sql_types::Jsonb)]
        records: Value,
    }
    let superseded_audit = diesel::sql_query(
        "SELECT jsonb_build_object(
            'superseded_by', superseded_by, 'withdrawn_by', withdrawn_by,
            'withdrawn_revision', withdrawn_purchase_revision, 'applied', approval IS NOT NULL
         ) AS records
         FROM mcp_purchase_correction_proposals WHERE id = $1",
    )
    .bind::<diesel::sql_types::Uuid, _>(previous)
    .get_result::<Audit>(&mut *conn)
    .await
    .unwrap()
    .records;
    assert_eq!(
        superseded_audit,
        json!({
            "superseded_by": first,
            "withdrawn_by": actor.member_id,
            "withdrawn_revision": 1,
            "applied": false,
        })
    );
    let audit = diesel::sql_query(
        "SELECT jsonb_build_object(
             'withdrawn_by', q.withdrawn_by, 'base_revision', q.base_revision,
             'withdrawn_revision', q.withdrawn_purchase_revision, 'reason', q.reason,
             'superseded', q.superseded_by IS NOT NULL, 'applied', q.approval IS NOT NULL,
             'purchase_revision', p.revision, 'purchase_time', p.occurred_at,
             'adjustments', (SELECT count(*) FROM recorded_purchase_adjustments a WHERE a.purchase_id=p.id)
         ) AS records
         FROM mcp_purchase_correction_proposals q JOIN purchases p ON p.id=q.purchase_id
         WHERE q.id=$1",
    )
    .bind::<diesel::sql_types::Uuid, _>(second)
    .get_result::<Audit>(&mut *conn)
    .await
    .unwrap()
    .records;
    assert_eq!(
        audit,
        json!({
            "withdrawn_by":actor.member_id,"base_revision":1,"withdrawn_revision":2,
            "reason":"Correct the receipt amount","superseded":false,"applied":false,
            "purchase_revision":2,"purchase_time":"2026-01-01T00:00:00+00:00","adjustments":2,
        })
    );
    assert_eq!(
        live_outstanding(&mut conn, actor.household_id, as_of)
            .await
            .unwrap(),
        before
    );

    // 別品目を含む会計で、指定した店名・品目だけを変更する。
    conn.batch_execute(
        "INSERT INTO purchase_items (id,household_id,purchase_id,name,amount_yen)
         VALUES ('00000000-0000-0000-0000-000000000041',
          '00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000004','Other item',101);
         INSERT INTO purchase_item_member_allocations (household_id,purchase_id,item_id,member_id,weight,amount_yen)
         VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000004',
          '00000000-0000-0000-0000-000000000041','00000000-0000-0000-0000-000000000003',1,101);",
    ).await.unwrap();
    let first_item = Uuid::from_u128(0x40);
    let untouched = Uuid::from_u128(0x41);
    let patch_proposal = async |revision, key: &str, patch: Value| {
        let parsed: cross_context_postgres::selective_purchase_correction::CorrectionPatch =
            serde_json::from_value(patch.clone()).unwrap();
        let (household_id, mut proposed) =
            cross_context_postgres::selective_purchase_correction::inspect(
                &pool,
                actor.member_id,
                purchase_a,
                revision,
                parsed.clone(),
            )
            .await
            .unwrap();
        proposed["webPatch"] = patch;
        cross_context_postgres::mcp_purchase_correction_proposals::record(
            &pool,
            cross_context_postgres::mcp_purchase_correction_proposals::CorrectionProposalInput {
                household_id,
                actor_id: actor.member_id,
                purchase_id: purchase_a,
                expected_revision: revision,
                idempotency_key: key.to_owned(),
                reason: "Correct selected values".into(),
                proposed,
                member_ids: parsed.member_ids(),
                category_ids: parsed.category_ids(),
                item_ids: parsed.item_ids(),
            },
        )
        .await
        .unwrap()
    };
    let patch = patch_proposal(2,"item-correction",json!({
        "merchant":"New merchant","items":[{"id":first_item,"name":"Corrected item","amountYen":1201}],
    })).await;
    let active = run_mcp(LIST, json!({"household_id":actor.household_id}))
        .await
        .unwrap();
    assert!(
        active["proposals"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != json!(patch))
    );
    assert!(
        core::preview(
            &pool,
            Actor {
                member_id: Uuid::from_u128(3),
                ..actor
            },
            vec![patch],
            replacement,
        )
        .await
        .is_err()
    );
    assert!(
        run_mcp(WITHDRAW, withdrawal(patch, 2, 2, true))
            .await
            .is_err()
    );
    let apply_patch = async |proposal| {
        let mut request = json!({"household_id":actor.household_id,"proposal_ids":[proposal]});
        let preview = run_mcp(PREVIEW, request.clone()).await.unwrap();
        assert!(preview["preview_id"].is_string(), "{preview}");
        request["preview_id"] = preview["preview_id"].clone();
        assert_eq!(run_mcp(APPLY, request).await.unwrap(), preview);
        preview
    };
    let preview = apply_patch(patch).await;
    assert_eq!(preview["changes"][0]["before_yen"], 1301);
    assert_eq!(preview["changes"][0]["after_yen"], 1302);
    assert_eq!(
        purchase_items::table
            .find(untouched)
            .select((purchase_items::name, purchase_items::revision))
            .first::<(String, i64)>(&mut *conn)
            .await
            .unwrap(),
        ("Other item".to_owned(), 1),
    );
    assert_eq!(
        purchases::table
            .find(purchase_a)
            .select(purchases::merchant)
            .first::<String>(&mut *conn)
            .await
            .unwrap(),
        "New merchant"
    );

    let all = patch_proposal(3,"whole-bill-allocation",json!({
        "allMemberAllocations":[{"memberId":actor.member_id,"weight":1},{"memberId":Uuid::from_u128(3),"weight":1}]
    })).await;
    let preview = apply_patch(all).await;
    assert_eq!(
        preview["changes"][0]["before_yen"],
        preview["changes"][0]["after_yen"]
    );
    use horse_postgres_common::schema::public::purchase_item_member_allocations as shares;
    let owner = shares::table
        .filter(shares::purchase_id.eq(purchase_a))
        .filter(shares::member_id.eq(actor.member_id))
        .order(shares::item_id.asc())
        .select(shares::amount_yen)
        .load::<i64>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(owner, vec![601, 51]);

    let moved = patch_proposal(
        4,
        "move-next-month",
        json!({"occurredAt":"2026-02-01T00:10:00+09:00"}),
    )
    .await;
    let moved_preview = apply_patch(moved).await;
    assert_eq!(
        moved_preview["settlement_before"],
        moved_preview["settlement_after"],
    );
    let category_sum = async |start: chrono::NaiveDate, end: chrono::NaiveDate| {
        #[derive(diesel::QueryableByName)]
        struct Total {
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            amount: i64,
        }

        let mut connection = pool.get().await.unwrap();
        diesel::sql_query(
            "SELECT COALESCE(sum(amount_yen),0)::bigint AS amount
             FROM category_spending_facts
             WHERE purchase_id = $1
               AND (occurred_at AT TIME ZONE 'Asia/Tokyo')::date >= $2
               AND (occurred_at AT TIME ZONE 'Asia/Tokyo')::date < $3",
        )
        .bind::<diesel::sql_types::Uuid, _>(purchase_a)
        .bind::<diesel::sql_types::Date, _>(start)
        .bind::<diesel::sql_types::Date, _>(end)
        .get_result::<Total>(&mut *connection)
        .await
        .unwrap()
        .amount
    };
    let month = |month| chrono::NaiveDate::from_ymd_opt(2026, month, 1).unwrap();
    assert_eq!(category_sum(month(1), month(2)).await, 0);
    assert_eq!(category_sum(month(2), month(3)).await, 1302);

    let cancellation_input =
        || cross_context_postgres::mcp_purchase_correction_proposals::CorrectionProposalInput {
            household_id: actor.household_id,
            actor_id: actor.member_id,
            purchase_id: purchase_a,
            expected_revision: 5,
            idempotency_key: "cancel-recorded".into(),
            reason: "Duplicate confirmed purchase".into(),
            proposed: json!({"mcpCancelPatch":{"cancel":true}}),
            member_ids: vec![],
            category_ids: vec![],
            item_ids: vec![],
        };
    let cancellation = cross_context_postgres::mcp_purchase_correction_proposals::record(
        &pool,
        cancellation_input(),
    )
    .await
    .unwrap();
    assert_eq!(
        cross_context_postgres::mcp_purchase_correction_proposals::record(
            &pool,
            cancellation_input(),
        )
        .await
        .unwrap(),
        cancellation,
    );
    let mut request = json!({"household_id":actor.household_id,"proposal_ids":[cancellation]});
    let preview = run_mcp(PREVIEW, request.clone()).await.unwrap();
    assert_eq!(preview["changes"][0]["before_yen"], 1302);
    assert_eq!(preview["changes"][0]["after_yen"], 0);
    assert_eq!(preview["changes"][0]["proposed"]["cancelled"], true);
    assert_ne!(preview["settlement_before"], preview["settlement_after"]);
    assert_eq!(category_sum(month(2), month(3)).await, 1302);
    request["preview_id"] = preview["preview_id"].clone();
    assert_eq!(run_mcp(APPLY, request.clone()).await.unwrap(), preview);
    assert_eq!(run_mcp(APPLY, request).await.unwrap(), preview);
    assert_eq!(category_sum(month(2), month(3)).await, 0);
    assert_eq!(
        purchases::table
            .find(purchase_a)
            .select((
                purchases::status,
                purchases::review_status,
                purchases::revision,
            ))
            .first::<(String, String, i64)>(&mut *conn)
            .await
            .unwrap(),
        ("POSTED".to_owned(), "deleted".to_owned(), 6),
    );
    assert_eq!(
        purchase_items::table
            .find(untouched)
            .select(purchase_items::amount_yen)
            .first::<i64>(&mut *conn)
            .await
            .unwrap(),
        101,
    );
    drop(conn);
    postgres.terminate().await.unwrap();
}
