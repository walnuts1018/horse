use bookkeeping_domain::{
    ItemId, PurchaseId, Yen,
    purchase_commands::{
        CreatePurchaseCommand, CreatePurchaseItem, DatePrecision, PurchaseOccurredAt,
        PurchaseOrigin,
    },
    purchase_payer::PurchasePayer,
};
use chrono::{TimeZone, Utc};
use cross_context_postgres::create_purchase_workflow::{
    McpPendingPurchase, McpPurchaseConfidence, McpPurchaseError, McpPurchaseEvidence,
    SimplePurchaseDetails, create_mcp_pending_purchase, find_mcp_purchase_registration,
};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::{
    evidence_links, idempotency_records, purchase_items, purchases, source_confirmations,
};
use household_postgres::household_query::list_households_for_oidc_subject;
use uuid::Uuid;

#[tokio::test]
async fn pending_purchase_uses_the_same_web_member_and_commits_evidence_atomically() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households(id, name) VALUES
            ('00000000-0000-0000-0000-000000000101', 'MCP fixture'),
            ('00000000-0000-0000-0000-000000000109', 'Other household');
         INSERT INTO members(id, oidc_subject, display_name) VALUES
            ('00000000-0000-0000-0000-000000000102', 'fixture-owner', 'Owner'),
            ('00000000-0000-0000-0000-000000000108', 'fixture-member', 'Member');
         INSERT INTO household_members(household_id, member_id, role) VALUES
            ('00000000-0000-0000-0000-000000000101', '00000000-0000-0000-0000-000000000102', 'OWNER'),
            ('00000000-0000-0000-0000-000000000101', '00000000-0000-0000-0000-000000000108', 'MEMBER');
         INSERT INTO pools(id, household_id, name, kind) VALUES
            ('00000000-0000-0000-0000-000000000103', '00000000-0000-0000-0000-000000000101', 'Default', 'PERSONAL');
         INSERT INTO allocation_defaults(household_id,version,pool_id,weight) VALUES
            ('00000000-0000-0000-0000-000000000101', 1, '00000000-0000-0000-0000-000000000103', 1);
         INSERT INTO source_documents(id,household_id,sha256,object_key,mime_type,source_kind,created_by)
             VALUES ('00000000-0000-0000-0000-000000000105','00000000-0000-0000-0000-000000000101',
                     repeat('0',64),'fixture-receipt','application/pdf','receipt','00000000-0000-0000-0000-000000000102');",
    ).await.unwrap();
    let ids = |s: &str| Uuid::parse_str(&format!("00000000-0000-0000-0000-000000000{s}")).unwrap();
    let make = |document_id, fingerprint| McpPendingPurchase {
        household_id: ids("101"),
        recording: None,
        evidence: Some(McpPurchaseEvidence {
            document_id,
            source_reference: Some("receipt-1".into()),
            rationale: Some("Same shop and total".into()),
            agent_display_name: None,
            confidence: Some(McpPurchaseConfidence::High),
        }),
        idempotency_key: "mcp-fixture-draft-1".into(),
        request_fingerprint: [fingerprint; 32],
        purchase: CreatePurchaseCommand {
            purchase_id: PurchaseId::new(ids("106").to_string()).unwrap(),
            occurred_at: PurchaseOccurredAt::new(
                Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap(),
            ),
            date_precision: DatePrecision::DateOnly,
            merchant: "Shop".into(),
            origin: PurchaseOrigin::Manual,
            source_document_id: None,
            source_reference: None,
            receipt_candidate_id: None,
            manual_amount_override_reason: None,
            items: vec![CreatePurchaseItem {
                item_id: ItemId::new(ids("107").to_string()).unwrap(),
                name: "Item".into(),
                amount_yen: Yen::new(100).unwrap(),
                category_id: None,
                product_variant_id: None,
                quantity: None,
                printed_unit_price: None,
                requested_allocations: vec![],
            }],
            payments: vec![],
        },
    };
    let actor_id = ids("108");
    let memberships = list_households_for_oidc_subject(&pool, "fixture-member")
        .await
        .unwrap();
    assert_eq!(memberships.len(), 1);
    assert_eq!(memberships[0].actor_id, actor_id);
    assert_eq!(memberships[0].household_id, ids("101"));
    assert!(
        list_households_for_oidc_subject(&pool, "unknown")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        create_mcp_pending_purchase(&pool, actor_id, "fixture-owner", make(ids("105"), 1)).await,
        Err(McpPurchaseError::Forbidden)
    ));
    let mut another_household = make(ids("105"), 1);
    another_household.household_id = ids("109");
    assert!(matches!(
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", another_household).await,
        Err(McpPurchaseError::Forbidden)
    ));
    assert!(matches!(
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", make(ids("199"), 1)).await,
        Err(McpPurchaseError::InvalidEvidence)
    ));
    assert_eq!(
        idempotency_records::table
            .count()
            .get_result::<i64>(&mut *conn)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        purchases::table
            .count()
            .get_result::<i64>(&mut *conn)
            .await
            .unwrap(),
        0
    );

    let written =
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", make(ids("105"), 1))
            .await
            .unwrap();
    assert!(written.created);
    assert_eq!(written.purchase_id, ids("106").to_string());
    let registration_key = "mcp-fixture-draft-1";
    assert_eq!(
        find_mcp_purchase_registration(&pool, ids("101"), actor_id, registration_key)
            .await
            .unwrap(),
        Some(ids("106"))
    );
    assert_eq!(
        find_mcp_purchase_registration(&pool, ids("101"), ids("102"), registration_key)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        find_mcp_purchase_registration(&pool, ids("109"), actor_id, registration_key)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        find_mcp_purchase_registration(&pool, ids("101"), actor_id, "not-registered")
            .await
            .unwrap(),
        None
    );

    let replay =
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", make(ids("105"), 1))
            .await
            .unwrap();
    assert!(!replay.created);
    assert_eq!(written.purchase_id, replay.purchase_id);
    assert!(matches!(
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", make(ids("105"), 2)).await,
        Err(McpPurchaseError::Workflow(_))
    ));

    let state = purchases::table
        .find(ids("106"))
        .select((
            purchases::status,
            purchases::review_status,
            purchases::created_by_kind,
            purchases::created_by,
        ))
        .first::<(String, String, String, Uuid)>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(
        state,
        ("DRAFT".into(), "pending".into(), "agent".into(), actor_id)
    );
    let item_created_by_kind = purchase_items::table
        .find(ids("107"))
        .select(purchase_items::created_by_kind)
        .first::<String>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(item_created_by_kind, "agent");
    assert_eq!(
        source_confirmations::table
            .count()
            .get_result::<i64>(&mut *conn)
            .await
            .unwrap(),
        0
    );
    let stored = evidence_links::table
        .filter(evidence_links::entity_id.eq(ids("106")))
        .select(evidence_links::observation)
        .first::<serde_json::Value>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(stored["rationale"], "Same shop and total");
    assert_eq!(stored["confidence"], "high");
    conn.batch_execute(
        "INSERT INTO payment_identifiers (id, household_id, label, kind, used_by_member_id) VALUES
           ('00000000-0000-0000-0000-000000000111', '00000000-0000-0000-0000-000000000101',
            'Family card', 'SHARED', '00000000-0000-0000-0000-000000000108');",
    )
    .await
    .unwrap();
    let mut new = make(ids("105"), 3);
    new.idempotency_key = "mcp-new-contract".into();
    new.evidence.as_mut().unwrap().source_reference = Some("receipt-2".into());
    new.purchase.purchase_id = PurchaseId::new(ids("112").to_string()).unwrap();
    new.purchase.items[0].item_id = ItemId::new(ids("113").to_string()).unwrap();
    new.recording = Some(SimplePurchaseDetails {
        payer: None,
        payment_identifier: Some("family card".into()),
        allocations: vec![(actor_id, 1)],
        item_allocations: vec![
            bookkeeping_application::simple_purchase::RecordedItemAllocation {
                amount: bookkeeping_domain::RecordedYen::new(100).unwrap(),
                weights: vec![],
            },
        ],
    });
    create_mcp_pending_purchase(&pool, actor_id, "fixture-member", new)
        .await
        .unwrap();
    let new = cross_context_postgres::purchase_command_result::load_purchase_command_result(
        &pool,
        ids("101"),
        ids("112"),
    )
    .await
    .unwrap();
    assert_eq!(new.payer, Some(PurchasePayer::Shared));
    assert_eq!(new.status, "DRAFT");
    assert_eq!(
        new.review_status,
        bookkeeping_domain::review::ReviewStatus::Pending
    );
    assert_eq!(new.items[0].member_allocations[0].amount_yen, 100);
    conn.batch_execute("UPDATE payment_identifiers SET label='New name', used_by_member_id=NULL")
        .await
        .unwrap();
    let snapshot = evidence_links::table
        .filter(evidence_links::entity_id.eq(ids("112")))
        .select(evidence_links::observation)
        .first::<serde_json::Value>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(snapshot["paymentIdentifier"]["label"], "Family card");
    assert_eq!(
        snapshot["paymentIdentifier"]["usedByMemberId"],
        ids("108").to_string()
    );
    assert_eq!(snapshot["paymentIdentifier"]["payer"]["kind"], "SHARED");

    let mut without_document = make(ids("105"), 4);
    without_document.evidence = None;
    without_document.idempotency_key = "mcp-without-document".into();
    without_document.purchase.purchase_id = PurchaseId::new(ids("114").to_string()).unwrap();
    without_document.purchase.merchant.clear();
    without_document.purchase.date_precision = DatePrecision::DateTime;
    let item = &mut without_document.purchase.items[0];
    item.item_id = ItemId::new(ids("115").to_string()).unwrap();
    let unit = bookkeeping_domain::purchase_commands::QuantityUnit::Piece;
    let quantity = bookkeeping_domain::purchase_commands::Measure::new(2, 1, unit).unwrap();
    item.quantity = Some(quantity);
    item.printed_unit_price = Some(bookkeeping_domain::purchase_commands::PrintedUnitPrice {
        amount_yen: Yen::new(100).unwrap(),
        basis: bookkeeping_domain::purchase_commands::Measure::new(1, 1, unit).unwrap(),
    });
    without_document.recording = Some(SimplePurchaseDetails {
        payer: None,
        payment_identifier: None,
        allocations: vec![(actor_id, 1)],
        item_allocations: vec![
            bookkeeping_application::simple_purchase::RecordedItemAllocation {
                amount: bookkeeping_domain::RecordedYen::new(100).unwrap(),
                weights: vec![],
            },
        ],
    });
    assert!(
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", without_document)
            .await
            .unwrap()
            .created
    );
    let stored = cross_context_postgres::purchase_command_result::load_purchase_command_result(
        &pool,
        ids("101"),
        ids("114"),
    )
    .await
    .unwrap();
    assert_eq!(stored.status, "DRAFT");
    assert_eq!(
        stored.review_status,
        bookkeeping_domain::review::ReviewStatus::Pending
    );
    assert!(!stored.has_evidence && stored.merchant.is_empty());
    assert_eq!(stored.payer, Some(PurchasePayer::Unknown));
    assert_eq!(stored.date_precision, "DATE_TIME");
    assert_eq!(stored.items[0].quantity_numerator, Some(2));
    assert_eq!(stored.items[0].printed_unit_price_yen, Some(100));

    conn.batch_execute(
        "UPDATE household_members SET left_at=now()
          WHERE household_id='00000000-0000-0000-0000-000000000101'
            AND member_id='00000000-0000-0000-0000-000000000108'",
    )
    .await
    .unwrap();
    assert!(
        list_households_for_oidc_subject(&pool, "fixture-member")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        create_mcp_pending_purchase(&pool, actor_id, "fixture-member", make(ids("105"), 1)).await,
        Err(McpPurchaseError::Forbidden)
    ));
    assert_eq!(
        find_mcp_purchase_registration(&pool, ids("101"), actor_id, registration_key)
            .await
            .unwrap(),
        None
    );
    drop(conn);
    drop(pool);
    postgres.terminate().await.unwrap();
}
