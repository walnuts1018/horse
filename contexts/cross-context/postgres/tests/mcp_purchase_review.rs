use bookkeeping_application::{
    purchase_mutations::{ReviewPurchaseCommand, ReviewPurchaseDecision},
    workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::review::ReviewStatus;
use cross_context_postgres::mcp_purchase_correction_proposals::{
    CorrectionProposalError, CorrectionProposalInput, record as record_proposal,
};
use cross_context_postgres::mcp_purchase_reviews::{
    ExecuteRequest, McpPurchaseReviewAction, McpReviewError, PreviewRequest, ReviewActor,
    ReviewPreview, ReviewTarget, execute, list_reopenable, preview,
};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::{
    evidence_links, household_members, purchase_items, purchases,
};
use uuid::Uuid;

#[tokio::test]
async fn active_household_members_can_review_using_an_unchanged_single_use_preview() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let ids = |value| Uuid::from_u128(value);
    let (household, owner, member, purchase, other_household) =
        (ids(1), ids(2), ids(3), ids(4), ids(6));
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES
             ('00000000-0000-0000-0000-000000000001', '生活費'),
             ('00000000-0000-0000-0000-000000000006', '別の家計簿');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
             ('00000000-0000-0000-0000-000000000002', 'owner-subject', 'Owner'),
             ('00000000-0000-0000-0000-000000000003', 'member-subject', 'Member');
         INSERT INTO household_members (household_id, member_id, role) VALUES
             ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER'),
             ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER'),
             ('00000000-0000-0000-0000-000000000006', '00000000-0000-0000-0000-000000000002', 'OWNER');
         INSERT INTO purchases (id, household_id, occurred_at, merchant, status, revision, allocation_rule_version, created_by, review_status, created_by_kind)
             VALUES ('00000000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000001',
                     '2026-01-01T00:00:00Z', 'Market', 'DRAFT', 1, 0, '00000000-0000-0000-0000-000000000002', 'pending', 'agent');
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen, revision) VALUES
             ('00000000-0000-0000-0000-000000000005', '00000000-0000-0000-0000-000000000001',
              '00000000-0000-0000-0000-000000000004', 'Item', 900, 1);
         INSERT INTO purchase_payers (purchase_id, household_id, kind, member_id) VALUES
             ('00000000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000001',
              'MEMBER', '00000000-0000-0000-0000-000000000002');
         INSERT INTO purchase_item_member_allocations (household_id, purchase_id, item_id, member_id, weight, amount_yen) VALUES
             ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000004',
              '00000000-0000-0000-0000-000000000005','00000000-0000-0000-0000-000000000003',1,900);",
    )
    .await
    .unwrap();
    let actor = ReviewActor {
        household_id: household,
        member_id: member,
    };
    let action = McpPurchaseReviewAction::Confirm;
    let target = ReviewTarget {
        purchase_id: purchase,
        revision: 1,
    };
    let request = || PreviewRequest {
        actor,
        action,
        purchases: vec![target],
        agent_display_name: Some("AIアプリ1".into()),
    };
    let unauthorized = PreviewRequest {
        actor: ReviewActor {
            household_id: other_household,
            member_id: member,
        },
        ..request()
    };
    assert!(matches!(
        preview(&pool, unauthorized).await,
        Err(McpReviewError::PermissionRequired)
    ));
    let other_household_owner = ReviewActor {
        household_id: other_household,
        member_id: owner,
    };
    assert!(matches!(
        preview(
            &pool,
            PreviewRequest {
                actor: other_household_owner,
                ..request()
            }
        )
        .await,
        Err(McpReviewError::ConflictingPreview)
    ));

    let rejection = preview(
        &pool,
        PreviewRequest {
            action: McpPurchaseReviewAction::Reject,
            ..request()
        },
    )
    .await
    .unwrap();
    let rejection_view = rejection.tool_view();
    assert_eq!(rejection_view["impact"]["members"], serde_json::json!([]));
    assert_eq!(
        rejection_view["impact"]["pending"]["before"]["total_yen"],
        900
    );
    assert_eq!(rejection_view["impact"]["pending"]["after"]["total_yen"], 0);
    assert!(
        rejection_view["summary"]
            .as_str()
            .unwrap()
            .contains("確定済みの精算: 変更なし")
    );
    assert!(
        rejection_view["summary"]
            .as_str()
            .unwrap()
            .contains("\"Member\"の見込み差引: -900円 → 0円")
    );

    let original = preview(&pool, request()).await.unwrap();
    let execution = |from: &ReviewPreview| {
        let arguments = from.execution_arguments(household);
        ExecuteRequest {
            actor,
            action,
            preview_id: from.preview_id,
            selection_fingerprint: None,
            purchases: vec![target],
            total_yen: 900,
            summary: arguments["summary"].as_str().unwrap().to_owned(),
        }
    };
    assert_eq!(
        purchases::table
            .find(purchase)
            .select((purchases::revision, purchases::review_status))
            .first::<(i64, String)>(&mut *conn)
            .await
            .unwrap(),
        (1, "pending".to_owned()),
    );
    let summary = original.execution_arguments(household)["summary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(summary.contains("900円"));
    assert!(summary.contains("Member"));
    assert!(summary.contains("未確認の見込み: 1件・900円 → 0件・0円"));
    assert!(summary.contains("\"Member\"の未精算額: 0円 → -900円"));
    let mut forged_summary = execution(&original);
    forged_summary.summary = "変更はありません".into();
    assert!(matches!(
        execute(&pool, forged_summary).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    let mut wrong_actor = execution(&original);
    wrong_actor.actor.member_id = owner;
    assert!(matches!(
        execute(&pool, wrong_actor).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    let mut wrong_household = execution(&original);
    wrong_household.actor = other_household_owner;
    assert!(matches!(
        execute(&pool, wrong_household).await,
        Err(McpReviewError::ConflictingPreview)
    ));

    diesel::update(household_members::table.find((household, member)))
        .set(household_members::left_at.eq(Some(chrono::Utc::now())))
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(matches!(
        execute(&pool, execution(&original)).await,
        Err(McpReviewError::PermissionRequired)
    ));
    diesel::update(household_members::table.find((household, member)))
        .set((
            household_members::left_at.eq(None::<chrono::DateTime<chrono::Utc>>),
            household_members::joined_at.eq(chrono::Utc::now()),
        ))
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(matches!(
        execute(&pool, execution(&original)).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    let expired = preview(&pool, request()).await.unwrap();
    diesel::sql_query("UPDATE mcp_purchase_review_previews SET expires_at = clock_timestamp() - interval '1 second' WHERE id = $1")
        .bind::<diesel::sql_types::Uuid, _>(expired.preview_id).execute(&mut *conn).await.unwrap();
    assert!(matches!(
        execute(&pool, execution(&expired)).await,
        Err(McpReviewError::ConflictingPreview)
    ));

    let stale = preview(&pool, request()).await.unwrap();
    diesel::update(purchases::table.find(purchase))
        .set((
            purchases::revision.eq(2),
            purchases::merchant.eq("Updated market"),
        ))
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(matches!(
        execute(&pool, execution(&stale)).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    let new_target = ReviewTarget {
        revision: 2,
        ..target
    };
    let fresh = preview(
        &pool,
        PreviewRequest {
            purchases: vec![new_target],
            ..request()
        },
    )
    .await
    .unwrap();
    conn.batch_execute(
        "INSERT INTO purchases (id, household_id, occurred_at, merchant, status, allocation_rule_version, created_by, review_status)
         VALUES ('00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000001',
                 '2099-01-01T00:00:00Z', 'Another unreviewed purchase', 'DRAFT', 0,
                 '00000000-0000-0000-0000-000000000002', 'pending');
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
         VALUES ('00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000030', 'Unassigned item', 500);",
    ).await.unwrap();
    assert!(matches!(
        execute(
            &pool,
            ExecuteRequest {
                purchases: vec![new_target],
                ..execution(&fresh)
            }
        )
        .await,
        Err(McpReviewError::ConflictingPreview)
    ));
    assert_eq!(
        purchases::table
            .find(purchase)
            .select(purchases::review_status)
            .first::<String>(&mut conn)
            .await
            .unwrap(),
        "pending",
    );
    let fresh = preview(
        &pool,
        PreviewRequest {
            purchases: vec![new_target],
            ..request()
        },
    )
    .await
    .unwrap();
    let fresh_execution = || ExecuteRequest {
        purchases: vec![new_target],
        ..execution(&fresh)
    };
    execute(&pool, fresh_execution()).await.unwrap();
    assert!(matches!(
        execute(&pool, fresh_execution()).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    assert_eq!(
        purchases::table
            .find(purchase)
            .select((purchases::review_status, purchases::confirmed_by_member_id))
            .first::<(String, Option<Uuid>)>(&mut *conn)
            .await
            .unwrap(),
        ("confirmed".to_owned(), Some(member)),
    );
    let ReviewAudit {
        actor_id,
        agent_display_name,
    } = diesel::sql_query(
        "SELECT actor_id, agent_display_name FROM mcp_purchase_review_actions WHERE id = $1",
    )
    .bind::<diesel::sql_types::Uuid, _>(fresh.preview_id)
    .get_result::<ReviewAudit>(&mut *conn)
    .await
    .unwrap();
    assert_eq!(actor_id, member);
    assert_eq!(agent_display_name.as_deref(), Some("AIアプリ1"));

    let proposal = || CorrectionProposalInput {
        household_id: household,
        actor_id: member,
        purchase_id: purchase,
        expected_revision: 3,
        idempotency_key: "correct-market-1".to_owned(),
        reason: "New receipt".to_owned(),
        proposed: serde_json::json!({
            "merchant": "Proposed market",
            "occurredAt": "2026-01-01T00:00:00+00:00",
            "datePrecision": "DATE_TIME",
            "recording": {
                "payer": {"kind": "MEMBER", "memberId": "TWVtYmVyOgAAAAAAAAAAAAAAAAAAAAI"},
                "memberAllocations": [{"memberId": "TWVtYmVyOgAAAAAAAAAAAAAAAAAAAAM", "weight": 1}]
            },
            "items": [{
                "id": "UHVyY2hhc2VJdGVtOgAAAAAAAAAAAAAAAAAAAAU",
                "value": {"name": "Item", "amountYen": 900}
            }]
        }),
        member_ids: vec![owner, member],
        category_ids: vec![],
        item_ids: vec![ids(5)],
    };
    let mut missing_time = proposal();
    missing_time
        .proposed
        .as_object_mut()
        .unwrap()
        .remove("occurredAt");
    assert!(matches!(
        record_proposal(&pool, missing_time).await,
        Err(CorrectionProposalError::InvalidReference)
    ));
    let proposal_id = record_proposal(&pool, proposal()).await.unwrap();
    assert_eq!(
        record_proposal(&pool, proposal()).await.unwrap(),
        proposal_id
    );
    assert_eq!(
        purchases::table
            .find(purchase)
            .select((purchases::merchant, purchases::revision))
            .first::<(String, i64)>(&mut *conn)
            .await
            .unwrap(),
        ("Updated market".to_owned(), 3),
    );

    let draft = ids(6);
    let linked_item = ids(7);
    let link = ids(9);
    conn.batch_execute(
        "INSERT INTO purchases (id, household_id, occurred_at, merchant, status, revision, allocation_rule_version, created_by, review_status)
         VALUES ('00000000-0000-0000-0000-000000000006', '00000000-0000-0000-0000-000000000001',
                 '2026-01-01T00:00:00Z', 'Draft market', 'DRAFT', 1, 0, '00000000-0000-0000-0000-000000000002', 'pending');
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
         VALUES ('00000000-0000-0000-0000-000000000007', '00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000006', 'Receipt item', 350);
         INSERT INTO source_documents (id, household_id, sha256, object_key, mime_type, source_kind, created_by)
         VALUES ('00000000-0000-0000-0000-000000000008', '00000000-0000-0000-0000-000000000001',
                 repeat('a', 64), 'fixture/receipt', 'image/jpeg', 'receipt', '00000000-0000-0000-0000-000000000002');
         INSERT INTO evidence_links (id, household_id, source_document_id, entity_kind, entity_id, item_id, created_by)
         VALUES ('00000000-0000-0000-0000-000000000009', '00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000008', 'purchase', '00000000-0000-0000-0000-000000000006',
                 '00000000-0000-0000-0000-000000000007', '00000000-0000-0000-0000-000000000002');",
    ).await.unwrap();
    let deletion_target = ReviewTarget {
        purchase_id: draft,
        revision: 1,
    };
    let deletion = preview(
        &pool,
        PreviewRequest {
            actor,
            action: McpPurchaseReviewAction::Delete,
            purchases: vec![deletion_target],
            agent_display_name: None,
        },
    )
    .await
    .unwrap();
    let deletion_view = deletion.tool_view();
    let outlook = &deletion_view["impact"]["pending"];
    assert_eq!(outlook["before"]["unknown_payer_yen"], 850);
    assert_eq!(outlook["after"]["unknown_payer_yen"], 500);
    assert_eq!(outlook["members"], serde_json::json!([]));
    assert!(
        deletion_view["summary"]
            .as_str()
            .unwrap()
            .contains("確定済みの精算: 変更なし")
    );
    assert!(
        deletion_view["summary"]
            .as_str()
            .unwrap()
            .contains("支払元不明の未確認分: 850円 → 500円")
    );
    execute(
        &pool,
        ExecuteRequest {
            actor,
            action: McpPurchaseReviewAction::Delete,
            preview_id: deletion.preview_id,
            selection_fingerprint: None,
            purchases: vec![deletion_target],
            total_yen: 350,
            summary: deletion.execution_arguments(household)["summary"]
                .as_str()
                .unwrap()
                .to_owned(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        purchases::table
            .find(draft)
            .select(purchases::review_status)
            .first::<String>(&mut conn)
            .await
            .unwrap(),
        "deleted"
    );
    let recovery_actor = ReviewActor {
        household_id: household,
        member_id: owner,
    };
    let recoverable = list_reopenable(&pool, recovery_actor, None, 25)
        .await
        .unwrap();
    assert_eq!(recoverable.purchases.len(), 1);
    assert_eq!(recoverable.purchases[0].purchase_id, draft);
    assert_eq!(recoverable.purchases[0].revision, 2);

    let restore = ReviewPurchaseCommand {
        actor_id: owner,
        purchase_id: draft,
        expected_revision: 2,
        decision: ReviewPurchaseDecision::Reopen,
        payer: None,
        idempotency_key: "restore-draft".into(),
        request_fingerprint: [5; 32],
    };
    use cross_context_postgres::purchase_review::review;
    assert!(matches!(
        review(
            &pool,
            ReviewPurchaseCommand {
                actor_id: ids(901),
                ..restore.clone()
            }
        )
        .await,
        Err(WorkflowFailure::NotFound)
    ));
    assert!(matches!(
        review(
            &pool,
            ReviewPurchaseCommand {
                expected_revision: 1,
                ..restore.clone()
            }
        )
        .await,
        Err(WorkflowFailure::Conflict)
    ));
    let restored = review(&pool, restore.clone()).await.unwrap();
    assert_eq!(restored.status, ReviewStatus::Pending);
    assert_eq!(restored.revision, 3);
    assert_eq!(review(&pool, restore).await.unwrap(), restored);
    let link_exists = diesel::select(diesel::dsl::exists(evidence_links::table.find(link)))
        .get_result::<bool>(&mut conn)
        .await
        .unwrap();
    assert!(link_exists);
    assert_eq!(
        purchase_items::table
            .find(linked_item)
            .select(purchase_items::amount_yen)
            .first::<i64>(&mut conn)
            .await
            .unwrap(),
        350
    );

    let eligible = list_reopenable(&pool, actor, None, 25).await.unwrap();
    assert_eq!(eligible.purchases.len(), 1);
    assert_eq!(eligible.purchases[0].purchase_id, purchase);
    assert_eq!(eligible.purchases[0].review_status, "confirmed");
    let reopen_target = ReviewTarget {
        purchase_id: purchase,
        revision: new_target.revision + 1,
    };
    let request = |actor| PreviewRequest {
        actor,
        action: McpPurchaseReviewAction::Reopen,
        purchases: vec![reopen_target],
        agent_display_name: None,
    };
    assert!(matches!(
        preview(&pool, request(recovery_actor)).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    let reopen = preview(&pool, request(actor)).await.unwrap();
    let execution = || ExecuteRequest {
        actor,
        action: McpPurchaseReviewAction::Reopen,
        preview_id: reopen.preview_id,
        selection_fingerprint: None,
        purchases: vec![reopen_target],
        total_yen: 900,
        summary: reopen.execution_arguments(household)["summary"]
            .as_str()
            .unwrap()
            .to_owned(),
    };
    assert_eq!(
        reopen.tool_view()["impact"]["pending"]["after"]["total_yen"]
            .as_i64()
            .unwrap()
            - reopen.tool_view()["impact"]["pending"]["before"]["total_yen"]
                .as_i64()
                .unwrap(),
        900
    );
    execute(&pool, execution()).await.unwrap();
    assert!(matches!(
        execute(&pool, execution()).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    let review_status = purchases::table
        .find(purchase)
        .select((purchases::status, purchases::review_status))
        .first::<(String, String)>(&mut conn)
        .await
        .unwrap();
    assert_eq!(review_status, ("DRAFT".to_owned(), "pending".to_owned()));
}

#[derive(diesel::QueryableByName)]
struct ReviewAudit {
    #[diesel(sql_type = diesel::sql_types::Uuid)]
    actor_id: Uuid,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    agent_display_name: Option<String>,
}

#[tokio::test]
async fn one_approved_preview_atomically_confirms_337_exact_purchase_revisions() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id,name) VALUES ('00000000-0000-0000-0000-000000000001','Bulk');
         INSERT INTO members (id,oidc_subject,display_name) VALUES ('00000000-0000-0000-0000-000000000002','bulk-owner','Owner');
         INSERT INTO household_members (household_id,member_id,role) VALUES
            ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER');
         INSERT INTO purchases(id,household_id,occurred_at,merchant,status,allocation_rule_version,created_by,review_status,created_by_kind)
         SELECT lpad(to_hex(num),32,'0')::uuid,'00000000-0000-0000-0000-000000000001',
             CASE WHEN num % 2 = 0 THEN '2026-01-10'::timestamptz ELSE '2026-02-10'::timestamptz END,
             'Shop','DRAFT', 0,'00000000-0000-0000-0000-000000000002','pending','agent'
         FROM generate_series(10,347) AS num;
         INSERT INTO purchase_items(id,household_id,purchase_id,name,amount_yen)
         SELECT lpad(to_hex(num+1000),32,'0')::uuid,'00000000-0000-0000-0000-000000000001',
             lpad(to_hex(num),32,'0')::uuid,'Item',100
         FROM generate_series(10,347) AS num;
         INSERT INTO purchase_payers(purchase_id,household_id,kind)
         SELECT id,household_id,'SHARED' FROM purchases;
         INSERT INTO purchase_item_member_allocations(household_id,purchase_id,item_id,member_id,weight,amount_yen)
         SELECT household_id,purchase_id,id,'00000000-0000-0000-0000-000000000002',1,amount_yen
         FROM purchase_items;",
    ).await.unwrap();
    let household = Uuid::from_u128(1);
    let owner = Uuid::from_u128(2);
    let actor = ReviewActor {
        household_id: household,
        member_id: owner,
    };
    let action = McpPurchaseReviewAction::Confirm;
    let mut targets = (10..347)
        .rev()
        .map(|num| ReviewTarget {
            purchase_id: Uuid::from_u128(num),
            revision: 1,
        })
        .collect::<Vec<_>>();
    let request = |purchases| PreviewRequest {
        actor,
        action,
        purchases,
        agent_display_name: None,
    };
    let result = preview(&pool, request(targets.clone())).await.unwrap();
    let execution = |preview: &ReviewPreview| {
        let args = preview.execution_arguments(household);
        assert!(args.get("purchases").is_none());
        assert_eq!(preview.tool_view()["count"], 337);
        assert_eq!(preview.tool_view()["impact"]["shared_after_yen"], -33_700);
        let selection_fingerprint = args["selection_fingerprint"].as_str().unwrap();
        assert!(
            args["summary"]
                .as_str()
                .unwrap()
                .contains(selection_fingerprint)
        );
        ExecuteRequest {
            actor,
            action,
            preview_id: preview.preview_id,
            purchases: Vec::new(),
            selection_fingerprint: Some(selection_fingerprint.into()),
            total_yen: args["total_yen"].as_i64().unwrap(),
            summary: args["summary"].as_str().unwrap().into(),
        }
    };
    assert!(matches!(
        execute(
            &pool,
            ExecuteRequest {
                selection_fingerprint: Some("0".repeat(64)),
                ..execution(&result)
            }
        )
        .await,
        Err(McpReviewError::ConflictingPreview)
    ));
    diesel::update(purchases::table.find(targets[0].purchase_id))
        .set(purchases::revision.eq(2))
        .execute(&mut conn)
        .await
        .unwrap();
    assert!(matches!(
        execute(&pool, execution(&result)).await,
        Err(McpReviewError::ConflictingPreview)
    ));
    assert_eq!(
        purchases::table
            .filter(purchases::review_status.eq("pending"))
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap(),
        338
    );

    targets[0].revision = 2;
    let refreshed = preview(&pool, request(targets)).await.unwrap();
    let (first, second) = tokio::join!(
        execute(&pool, execution(&refreshed)),
        execute(&pool, execution(&refreshed))
    );
    assert!(matches!(
        (first, second),
        (Ok(_), Err(McpReviewError::ConflictingPreview))
            | (Err(McpReviewError::ConflictingPreview), Ok(_))
    ));
    assert_eq!(
        purchases::table
            .filter(purchases::status.eq("POSTED"))
            .filter(purchases::confirmed_by_member_id.eq(owner))
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap(),
        337
    );
    assert_eq!(
        purchases::table
            .filter(purchases::id.eq(Uuid::from_u128(347)))
            .filter(purchases::review_status.eq("pending"))
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap(),
        1
    );
    use horse_postgres_common::schema::public::household_events;
    assert_eq!(
        household_events::table
            .filter(household_events::household_id.eq(household))
            .filter(household_events::event_type.eq("purchase.updated"))
            .filter(household_events::actor_id.eq(owner))
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap(),
        337
    );
    let actual = cross_context_postgres::settlement_query::live_outstanding(
        &mut conn,
        household,
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(actual.members[&owner.to_string()].net_yen, -33_700);
    #[derive(diesel::QueryableByName)]
    struct AuditCount {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        count: i64,
    }
    let audit = diesel::sql_query(
        "SELECT count(*) AS count FROM mcp_purchase_review_actions
         WHERE id = $1 AND household_id = $2 AND actor_id = $3 AND action = 'confirm'
           AND jsonb_array_length(purchase_rows) = 337",
    )
    .bind::<diesel::sql_types::Uuid, _>(refreshed.preview_id)
    .bind::<diesel::sql_types::Uuid, _>(household)
    .bind::<diesel::sql_types::Uuid, _>(owner)
    .get_result::<AuditCount>(&mut conn)
    .await
    .unwrap();
    assert_eq!(audit.count, 1);
}
