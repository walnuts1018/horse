use bookkeeping_application::{
    purchase_mutations::{
        BatchReviewCommand, PurchaseMutationHandler, ReviewPurchaseCommand, ReviewPurchaseDecision,
        ReviewPurchaseRejection,
    },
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
    purchase_command_result::{load_purchase_command_result, load_purchase_command_results},
    purchase_mutations::PostgresPurchaseMutationHandler,
    purchase_review,
    recorded_purchase_adjustment::{correct_recorded_purchase, read_recorded_purchase_baseline},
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
            item_allocations: vec![
                bookkeeping_application::simple_purchase::RecordedItemAllocation {
                    amount: bookkeeping_domain::RecordedYen::new(100).unwrap(),
                    weights: vec![],
                },
            ],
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

    let mut draft_input = command(draft_id, None);
    draft_input.purchase.date_precision = DatePrecision::DateTime;
    let draft = record_simple_purchase(&pool, draft_input).await.unwrap();
    assert!(draft.created);
    let draft = load_purchase_command_result(&pool, household_id, draft_id)
        .await
        .unwrap();
    assert_eq!(draft.status, "DRAFT");
    assert_eq!(draft.date_precision, "DATE_TIME");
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
    edit.details.item_allocations[0].amount = bookkeeping_domain::RecordedYen::new(140).unwrap();
    edit.details.item_allocations[0].weights = vec![(actor_id, 3), (Uuid::from_u128(3), 1)];
    edit_pending_purchase(
        &pool,
        EditPendingPurchase {
            expected_revision: 1,
            allocation_edit:
                bookkeeping_domain::purchase_commands::PurchaseAllocationEdit::Preserve,
            existing_items: Default::default(),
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
    assert_eq!(revised.date_precision, "DATE_ONLY");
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
    let baseline = read_recorded_purchase_baseline(&pool, actor_id, draft_id)
        .await
        .unwrap();
    assert_eq!(baseline.revision, adjusted.revision);
    assert_eq!(baseline.total_yen, 80);
    assert_eq!(baseline.payer, PurchasePayer::Shared);
    assert_eq!(baseline.member_amounts.get(&actor_id), Some(&40));
    assert_eq!(baseline.member_amounts.get(&Uuid::from_u128(3)), Some(&40));
    assert!(matches!(
        read_recorded_purchase_baseline(&pool, Uuid::from_u128(999), draft_id).await,
        Err(WorkflowFailure::NotFound)
    ));

    let one = adjusted.effective_settlement.as_ref().unwrap();
    assert_eq!(one.total_yen, baseline.total_yen);
    assert_eq!(one.payer, baseline.payer);
    assert_eq!(one.member_amounts, baseline.member_amounts);
    let listed = load_purchase_command_results(&pool, &[household_id], &[shared_id, draft_id])
        .await
        .unwrap();
    assert_eq!(
        listed
            .iter()
            .find(|purchase| purchase.id == draft_id)
            .unwrap()
            .effective_settlement,
        adjusted.effective_settlement,
    );
    assert!(
        listed
            .iter()
            .find(|purchase| purchase.id == shared_id)
            .unwrap()
            .effective_settlement
            .is_none()
    );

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
    let refund_id = Uuid::from_u128(50);
    let mut refund = command(refund_id, Some(PurchasePayer::Member(actor_id)));
    refund.details.item_allocations[0].amount = bookkeeping_domain::RecordedYen::new(-100).unwrap();
    refund.details.item_allocations[0].weights = vec![(actor_id, 1), (Uuid::from_u128(3), 1)];
    let before_refund = monthly().await;
    record_simple_purchase(&pool, refund).await.unwrap();
    let stored_refund = load_purchase_command_result(&pool, household_id, refund_id)
        .await
        .unwrap();
    assert_eq!(stored_refund.total_yen, -100);
    assert_eq!(stored_refund.items[0].amount_yen, -100);
    assert_eq!(
        stored_refund.items[0]
            .member_allocations
            .iter()
            .map(|share| share.amount_yen)
            .sum::<i64>(),
        -100,
    );
    assert_eq!(monthly().await, before_refund - 100);
    let correct_signed = |purchase_id: Uuid, revision, amount, key: &str| CorrectRecordedPurchase {
        actor_id,
        household_id,
        purchase_id,
        expected_revision: revision,
        idempotency_key: key.into(),
        request_fingerprint: [7; 32],
        replacement_total_yen: amount,
        payer: None,
        member_weights: vec![],
        reason: "Confirmed receipt corrected".into(),
    };
    let operation = correct_recorded_purchase(
        &pool,
        correct_signed(refund_id, 1, -120, "refund-corrected"),
    )
    .await
    .unwrap();
    assert_eq!(
        correct_recorded_purchase(
            &pool,
            correct_signed(refund_id, 1, -120, "refund-corrected")
        )
        .await
        .unwrap(),
        operation,
    );
    let revised_refund = load_purchase_command_result(&pool, household_id, refund_id)
        .await
        .unwrap();
    assert_eq!(revised_refund.revision, 2);
    assert_eq!(revised_refund.items[0].amount_yen, -100);
    assert_eq!(revised_refund.recorded_adjustments[0].amount_delta_yen, -20);
    correct_recorded_purchase(&pool, correct_signed(refund_id, 2, 0, "refund-cancelled"))
        .await
        .unwrap();
    let cancelled_refund = load_purchase_command_result(&pool, household_id, refund_id)
        .await
        .unwrap();
    assert_eq!(cancelled_refund.revision, 3);
    assert_eq!(
        cancelled_refund
            .recorded_adjustments
            .iter()
            .map(|adjustment| adjustment.amount_delta_yen)
            .sum::<i64>(),
        100
    );

    let offset_id = Uuid::from_u128(51);
    let mut offset = command(offset_id, Some(PurchasePayer::Shared));
    let mut returned = offset.purchase.items[0].clone();
    returned.item_id = ItemId::new(Uuid::from_u128(152).to_string()).unwrap();
    returned.name = "Return".into();
    offset.purchase.items.push(returned);
    offset.details.item_allocations.push(
        bookkeeping_application::simple_purchase::RecordedItemAllocation {
            amount: bookkeeping_domain::RecordedYen::new(-100).unwrap(),
            weights: vec![(Uuid::from_u128(3), 1)],
        },
    );
    record_simple_purchase(&pool, offset).await.unwrap();
    correct_recorded_purchase(&pool, correct_signed(offset_id, 1, 0, "offset-cancelled"))
        .await
        .unwrap();
    let cancelled_offset = load_purchase_command_result(&pool, household_id, offset_id)
        .await
        .unwrap();
    assert_eq!(cancelled_offset.revision, 2);
    assert_eq!(cancelled_offset.total_yen, 0);
    assert_eq!(cancelled_offset.recorded_adjustments[0].amount_delta_yen, 0);

    let ids = [Uuid::from_u128(40), Uuid::from_u128(41)];
    for id in ids {
        let recorded_at = Utc::now() - chrono::Duration::hours(1);
        let mut draft = command(id, None);
        draft.purchase.occurred_at = PurchaseOccurredAt::new(recorded_at);
        record_simple_purchase(&pool, draft).await.unwrap();
        let mut draft = command(id, Some(PurchasePayer::Member(actor_id)));
        draft.purchase.occurred_at = PurchaseOccurredAt::new(recorded_at);
        draft.details.item_allocations[0].weights = vec![(Uuid::from_u128(3), 1)];
        edit_pending_purchase(
            &pool,
            EditPendingPurchase {
                expected_revision: 1,
                allocation_edit:
                    bookkeeping_domain::purchase_commands::PurchaseAllocationEdit::Preserve,
                existing_items: Default::default(),
                submitted: draft,
            },
        )
        .await
        .unwrap();
    }
    let handler = PostgresPurchaseMutationHandler::new(pool.clone());
    let commands = ids
        .into_iter()
        .map(|purchase_id| ReviewPurchaseCommand {
            actor_id,
            purchase_id,
            expected_revision: 2,
            decision: ReviewPurchaseDecision::Confirm {
                confirm_unknown_payment: false,
            },
            payer: None,
            idempotency_key: format!("batch:{purchase_id}"),
            request_fingerprint: [6; 32],
        })
        .collect::<Vec<_>>();
    let request = BatchReviewCommand {
        household_id,
        actor_id,
        purchases: commands,
        expected: None,
    };
    let estimate = handler
        .confirm_purchase_batch(request.clone())
        .await
        .unwrap();
    assert_eq!(estimate.count, 2);
    assert_eq!(estimate.total_yen, 200);
    let impact = estimate
        .lines
        .iter()
        .find(|line| line.member_id == actor_id.to_string())
        .unwrap();
    assert_eq!(impact.after_yen - impact.before_yen, 200);
    for id in ids {
        assert_eq!(
            load_purchase_command_result(&pool, household_id, id)
                .await
                .unwrap()
                .status,
            "DRAFT"
        );
    }

    let mut stale = estimate.clone();
    stale.total_yen += 1;
    assert!(matches!(
        handler
            .confirm_purchase_batch(BatchReviewCommand {
                expected: Some(stale),
                ..request.clone()
            })
            .await,
        Err(WorkflowFailure::Conflict)
    ));
    for id in ids {
        assert_eq!(
            load_purchase_command_result(&pool, household_id, id)
                .await
                .unwrap()
                .revision,
            2
        );
    }
    let confirmed = BatchReviewCommand {
        expected: Some(estimate.clone()),
        ..request
    };
    assert_eq!(
        handler
            .confirm_purchase_batch(confirmed.clone())
            .await
            .unwrap(),
        estimate
    );
    assert_eq!(
        handler.confirm_purchase_batch(confirmed).await.unwrap(),
        estimate
    );
    for id in ids {
        assert_eq!(
            load_purchase_command_result(&pool, household_id, id)
                .await
                .unwrap()
                .status,
            "POSTED"
        );
    }

    let undo = ReviewPurchaseCommand {
        actor_id,
        purchase_id: ids[0],
        expected_revision: 3,
        decision: ReviewPurchaseDecision::Reopen,
        payer: None,
        idempotency_key: "undo-batch-purchase".into(),
        request_fingerprint: [7; 32],
    };
    assert!(matches!(
        purchase_review::review(
            &pool,
            ReviewPurchaseCommand {
                actor_id: Uuid::from_u128(3),
                ..undo.clone()
            }
        )
        .await,
        Err(WorkflowFailure::Conflict)
    ));
    let reopened = purchase_review::review(&pool, undo.clone()).await.unwrap();
    assert_eq!(
        purchase_review::review(&pool, undo).await.unwrap(),
        reopened
    );
    let restored = load_purchase_command_result(&pool, household_id, ids[0])
        .await
        .unwrap();
    assert_eq!(restored.status, "DRAFT");
    assert_eq!(restored.revision, 4);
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
