use bookkeeping_application::{
    purchase_mutations::{ReviewPurchaseCommand, ReviewPurchaseDecision, ReviewPurchaseRejection},
    simple_purchase::{
        CorrectRecordedPurchase, EditPendingPurchase, RecordSimplePurchase, SimplePurchaseDetails,
    },
    workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::{
    ItemId, PurchaseId, Yen,
    purchase_commands::{
        CreatePurchaseCommand, CreatePurchaseItem, DatePrecision, PurchaseOccurredAt,
        PurchaseOrigin,
    },
    purchase_payer::PurchasePayer,
};
use bookkeeping_postgres::monthly_spending_query::{
    monthly_category_spending, monthly_member_spending,
};
use chrono::{FixedOffset, TimeZone, Utc};
use cross_context_postgres::{
    purchase_command_result::load_purchase_command_result,
    purchase_review,
    recorded_purchase_adjustment::correct_recorded_purchase,
    simple_purchase::{edit_pending_purchase, record_simple_purchase},
};
use diesel::{QueryDsl, dsl::count_star};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::{accounts, journals};
use uuid::Uuid;

#[tokio::test]
async fn payer_drives_review_and_monthly_totals_without_creating_legacy_accounts() {
    let pg = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(pg.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(pg.connection_url())
        .await
        .unwrap();
    pool.get().await.unwrap().batch_execute(
        "INSERT INTO households (id, name) VALUES ('00000000-0000-0000-0000-000000000001', 'Fixture');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
           ('00000000-0000-0000-0000-000000000002', 'fixture-owner', 'Owner'),
           ('00000000-0000-0000-0000-000000000003', 'fixture-member', 'Member');
         INSERT INTO household_members (household_id, member_id, role) VALUES
           ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER'),
           ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER');
         INSERT INTO payment_identifiers (id, household_id, label, kind, used_by_member_id) VALUES
           ('00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000001',
            'Family card', 'SHARED', '00000000-0000-0000-0000-000000000003');",
    ).await.unwrap();

    let household_id = Uuid::from_u128(1);
    let actor_id = Uuid::from_u128(2);
    let draft_id = Uuid::from_u128(8);
    let shared_id = Uuid::from_u128(9);
    let command = |id: Uuid, payer: Option<PurchasePayer>| RecordSimplePurchase {
        household_id,
        actor_id,
        idempotency_key: id.to_string(),
        request_fingerprint: [3; 32],
        details: SimplePurchaseDetails {
            payer,
            payment_identifier: Some("family card".into()),
            allocations: vec![(actor_id, 1)],
            item_allocations: vec![vec![]],
        },
        purchase: CreatePurchaseCommand {
            purchase_id: PurchaseId::new(id.to_string()).unwrap(),
            occurred_at: PurchaseOccurredAt::new(
                Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap(),
            ),
            date_precision: DatePrecision::DateOnly,
            merchant: "Fixture shop".into(),
            origin: PurchaseOrigin::Manual,
            source_document_id: None,
            source_reference: None,
            receipt_candidate_id: None,
            manual_amount_override_reason: None,
            payments: vec![],
            items: vec![CreatePurchaseItem {
                item_id: ItemId::new(Uuid::from_u128(id.as_u128() + 100).to_string()).unwrap(),
                name: "Fixture item".into(),
                amount_yen: Yen::new(100).unwrap(),
                category_id: None,
                product_variant_id: None,
                quantity: None,
                printed_unit_price: None,
                requested_allocations: vec![],
            }],
        },
    };

    let draft = record_simple_purchase(&pool, command(draft_id, None))
        .await
        .unwrap();
    assert!(draft.created);
    let draft = load_purchase_command_result(&pool, household_id, draft_id)
        .await
        .unwrap();
    assert_eq!(draft.status, "DRAFT");
    assert_eq!(draft.payer, Some(PurchasePayer::Unknown));
    let shared = record_simple_purchase(&pool, command(shared_id, Some(PurchasePayer::Shared)))
        .await
        .unwrap();
    assert!(shared.created);
    let shared = load_purchase_command_result(&pool, household_id, shared_id)
        .await
        .unwrap();
    assert_eq!(shared.status, "POSTED");
    assert_eq!(shared.payer, Some(PurchasePayer::Shared));
    assert_eq!(shared.items[0].member_allocations[0].amount_yen, 100);
    assert!(
        !record_simple_purchase(&pool, command(shared_id, Some(PurchasePayer::Shared)))
            .await
            .unwrap()
            .created
    );

    let monthly = || async {
        monthly_category_spending(&pool, actor_id, household_id, "2026-12", "2026-12")
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.amount_yen)
            .sum::<i64>()
    };
    assert_eq!(monthly().await, 100);
    let review = ReviewPurchaseCommand {
        actor_id,
        purchase_id: draft_id,
        expected_revision: 1,
        decision: ReviewPurchaseDecision::Confirm {
            confirm_unknown_payment: true,
        },
        payer: None,
        idempotency_key: "confirm".into(),
        request_fingerprint: [4; 32],
    };
    assert!(matches!(
        purchase_review::review(&pool, review.clone()).await,
        Err(WorkflowFailure::Decision(
            ReviewPurchaseRejection::UnknownPayment
        ))
    ));
    let mut edit = command(draft_id, Some(PurchasePayer::Member(actor_id)));
    edit.purchase.items[0].amount_yen = Yen::new(140).unwrap();
    edit.details.item_allocations[0] = vec![(actor_id, 3), (Uuid::from_u128(3), 1)];
    edit_pending_purchase(
        &pool,
        EditPendingPurchase {
            expected_revision: 1,
            submitted: edit,
        },
    )
    .await
    .unwrap();
    let revised = load_purchase_command_result(&pool, household_id, draft_id)
        .await
        .unwrap();
    assert_eq!(revised.status, "DRAFT");
    assert_eq!(revised.revision, 2);
    assert_eq!(revised.items[0].id, draft.items[0].id);
    assert_eq!(revised.items[0].member_allocations[0].amount_yen, 105);
    assert_eq!(revised.items[0].member_allocations[1].amount_yen, 35);
    assert_eq!(monthly().await, 100);
    purchase_review::review(
        &pool,
        ReviewPurchaseCommand {
            expected_revision: 2,
            ..review
        },
    )
    .await
    .unwrap();
    assert_eq!(monthly().await, 240);
    let member_spending =
        monthly_member_spending(&pool, actor_id, household_id, "2026-12", "2026-12")
            .await
            .unwrap();
    assert!(!member_spending.has_unattributed_purchases);
    assert_eq!(member_spending.items.len(), 2);
    assert_eq!(member_spending.items[0].member_id, actor_id);
    assert_eq!(member_spending.items[0].amount_yen, 205);
    assert_eq!(member_spending.items[1].amount_yen, 35);
    let correction = || CorrectRecordedPurchase {
        actor_id,
        household_id,
        purchase_id: draft_id,
        expected_revision: 3,
        idempotency_key: "adjustment".into(),
        request_fingerprint: [5; 32],
        replacement_total_yen: 80,
        payer: Some(PurchasePayer::Shared),
        member_weights: vec![(actor_id, 1), (Uuid::from_u128(3), 1)],
        reason: "Corrected receipt".into(),
    };
    let first = correct_recorded_purchase(&pool, correction())
        .await
        .unwrap();
    assert_eq!(
        correct_recorded_purchase(&pool, correction())
            .await
            .unwrap(),
        first
    );
    let adjusted = load_purchase_command_result(&pool, household_id, draft_id)
        .await
        .unwrap();
    assert_eq!(adjusted.total_yen, 140);
    assert_eq!(adjusted.payer, Some(PurchasePayer::Member(actor_id)));
    assert_eq!(adjusted.recorded_adjustments.len(), 1);
    assert_eq!(adjusted.recorded_adjustments[0].amount_delta_yen, -60);
    assert_eq!(adjusted.recorded_adjustments[0].reason, "Corrected receipt");
    let adjustment_month = adjusted.recorded_adjustments[0]
        .occurred_at
        .with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
        .format("%Y-%m")
        .to_string();
    let category_sum: i64 = monthly_category_spending(
        &pool,
        actor_id,
        household_id,
        &adjustment_month,
        &adjustment_month,
    )
    .await
    .unwrap()
    .into_iter()
    .map(|entry| entry.amount_yen)
    .sum();
    assert_eq!(
        category_sum,
        if adjustment_month == "2026-12" {
            180
        } else {
            -60
        }
    );
    let burdens_after = monthly_member_spending(
        &pool,
        actor_id,
        household_id,
        &adjustment_month,
        &adjustment_month,
    )
    .await
    .unwrap()
    .items;
    assert_eq!(
        burdens_after
            .iter()
            .map(|entry| entry.amount_yen)
            .sum::<i64>(),
        category_sum
    );
    let mut stale = correction();
    stale.idempotency_key = "fresh-key-on-stale-revision".into();
    assert!(matches!(
        correct_recorded_purchase(&pool, stale).await,
        Err(WorkflowFailure::Conflict)
    ));
    let mut conn = pool.get().await.unwrap();
    assert_eq!(
        accounts::table
            .select(count_star())
            .first::<i64>(&mut conn)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        journals::table
            .select(count_star())
            .first::<i64>(&mut conn)
            .await
            .unwrap(),
        0
    );
}
