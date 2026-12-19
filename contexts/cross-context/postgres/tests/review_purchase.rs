use bookkeeping_application::{
    purchase_edit_mutations::{
        PurchaseEditFailure, PurchaseEditMutationHandler, PurchaseEditRequest,
    },
    purchase_mutations::{ReviewPurchaseCommand, ReviewPurchaseDecision, ReviewPurchaseRejection},
    workflow_failure::WorkflowFailure,
};
use bookkeeping_domain::{purchase_commands::UpdatePurchaseCommand, review::ReviewStatus};
use bookkeeping_postgres::monthly_spending_query::monthly_category_spending;
use cross_context_postgres::{
    purchase_edit_mutations::PostgresPurchaseEditMutationHandler, purchase_review, schema::public,
};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::connect;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn rejecting_a_posted_purchase_is_tenant_scoped_atomic_and_idempotent() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "
        INSERT INTO households(id, name) VALUES
            ('00000000-0000-0000-0000-000000000001', 'Review household'),
            ('00000000-0000-0000-0000-000000000002', 'Other household');
        INSERT INTO members(id, oidc_subject, display_name) VALUES
            ('00000000-0000-0000-0000-000000000010', 'reviewer', 'Reviewer'),
            ('00000000-0000-0000-0000-000000000011', 'outsider', 'Outsider');
        INSERT INTO household_members(household_id, member_id, role) VALUES
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER'),
            ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000011', 'OWNER');
        INSERT INTO purchases(id,household_id,occurred_at,merchant,status,created_by,
            allocation_rule_version,review_status) VALUES
            ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000001',
             '2026-11-12T00:00:00Z','Open','POSTED','00000000-0000-0000-0000-000000000010',1,'pending'),
            ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000001',
             '2026-10-12T00:00:00Z','Closed','POSTED','00000000-0000-0000-0000-000000000010',1,'pending'),
            ('00000000-0000-0000-0000-000000000022', '00000000-0000-0000-0000-000000000001',
             '2026-11-13T00:00:00Z','Confirmed','POSTED','00000000-0000-0000-0000-000000000010',1,'confirmed');
        INSERT INTO purchase_items(id,household_id,purchase_id,name,amount_yen) VALUES
            ('00000000-0000-0000-0000-000000000040','00000000-0000-0000-0000-000000000001',
             '00000000-0000-0000-0000-000000000020','Pending item',500),
            ('00000000-0000-0000-0000-000000000041','00000000-0000-0000-0000-000000000001',
             '00000000-0000-0000-0000-000000000022','Confirmed item',900);
        INSERT INTO accounting_periods(household_id,period_start,status,closed_by,closed_at) VALUES
            ('00000000-0000-0000-0000-000000000001','2026-10-01','CLOSED',
             '00000000-0000-0000-0000-000000000010','2026-11-01T00:00:00Z');
        INSERT INTO journals(id,household_id,source_kind,source_id,occurred_at,created_by,idempotency_key) VALUES
            ('00000000-0000-0000-0000-000000000030','00000000-0000-0000-0000-000000000001','purchase',
             '00000000-0000-0000-0000-000000000020','2026-11-12T00:00:00Z',
             '00000000-0000-0000-0000-000000000010','open-posted-purchase'),
            ('00000000-0000-0000-0000-000000000031','00000000-0000-0000-0000-000000000001','purchase',
             '00000000-0000-0000-0000-000000000021','2026-10-12T00:00:00Z',
             '00000000-0000-0000-0000-000000000010','closed-posted-purchase');
        INSERT INTO journal_entries(household_id,journal_id,line_no,debit_yen,credit_yen) VALUES
            ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000030',1,500,0),
            ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000030',2,0,500),
            ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000031',1,300,0),
            ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000031',2,0,300);",
    )
    .await
    .unwrap();

    let purchase_id = Uuid::from_u128(0x20);
    let closed_purchase_id = Uuid::from_u128(0x21);
    let original_journal_id = Uuid::from_u128(0x30);
    let original_closed_journal_id = Uuid::from_u128(0x31);
    let actor_id = Uuid::from_u128(0x10);
    let command = ReviewPurchaseCommand {
        actor_id,
        purchase_id,
        expected_revision: 1,
        decision: ReviewPurchaseDecision::Reject,
        payer: None,
        idempotency_key: "purchase-rejection".to_owned(),
        request_fingerprint: [1; 32],
    };
    assert!(matches!(
        purchase_review::review(
            &pool,
            ReviewPurchaseCommand {
                actor_id: Uuid::from_u128(0x11),
                ..command.clone()
            },
        )
        .await,
        Err(WorkflowFailure::NotFound)
    ));

    let monthly_total = || async {
        monthly_category_spending(&pool, actor_id, Uuid::from_u128(1), "2026-11", "2026-11")
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.amount_yen)
            .sum::<i64>()
    };
    assert_eq!(monthly_total().await, 900);

    let accepted = purchase_review::review(&pool, command.clone())
        .await
        .unwrap();
    assert_eq!(accepted.revision, 2);
    assert_eq!(accepted.status, ReviewStatus::Rejected);
    assert_eq!(monthly_total().await, 900);
    assert_eq!(
        purchase_review::review(&pool, command.clone())
            .await
            .unwrap(),
        accepted
    );
    assert!(matches!(
        purchase_review::review(
            &pool,
            ReviewPurchaseCommand {
                idempotency_key: "new-stale-request".to_owned(),
                request_fingerprint: [2; 32],
                ..command.clone()
            },
        )
        .await,
        Err(WorkflowFailure::Conflict)
    ));
    assert!(matches!(
        purchase_review::review(
            &pool,
            ReviewPurchaseCommand {
                purchase_id: closed_purchase_id,
                idempotency_key: "closed-request".to_owned(),
                request_fingerprint: [3; 32],
                ..command
            },
        )
        .await,
        Err(WorkflowFailure::Decision(
            ReviewPurchaseRejection::ClosedPeriod
        ))
    ));

    let editor = PostgresPurchaseEditMutationHandler::new(pool.clone());
    assert!(matches!(
        editor
            .update_purchase(PurchaseEditRequest {
                actor_id,
                household_id: Some(Uuid::from_u128(1)),
                value: UpdatePurchaseCommand {
                    purchase_id: purchase_id.to_string(),
                    base_revision: 2,
                    changed_fields: vec!["merchant".to_owned()],
                    occurred_at: None,
                    date_precision: None,
                    merchant: Some("Edited after rejection".to_owned()),
                    payment_allocations: None,
                },
            })
            .await,
        Err(PurchaseEditFailure::NotFound)
    ));

    use public::{household_events, journal_entries, journals, purchases};
    let rows = journals::table
        .filter(journals::source_id.eq(purchase_id))
        .order(journals::source_kind)
        .select(journals::id)
        .load::<Uuid>(&mut *conn)
        .await
        .unwrap();
    let [original, reversing] = rows.as_slice() else {
        panic!(
            "expected original and reversal journal, found {}",
            rows.len()
        );
    };
    assert_eq!(*original, original_journal_id);
    let original_entries = journal_entries::table
        .filter(journal_entries::journal_id.eq(*original))
        .order(journal_entries::line_no)
        .select((journal_entries::debit_yen, journal_entries::credit_yen))
        .load::<(i64, i64)>(&mut *conn)
        .await
        .unwrap();
    let reversed_entries = journal_entries::table
        .filter(journal_entries::journal_id.eq(*reversing))
        .order(journal_entries::line_no)
        .select((journal_entries::debit_yen, journal_entries::credit_yen))
        .load::<(i64, i64)>(&mut *conn)
        .await
        .unwrap();
    assert_eq!(original_entries, vec![(500, 0), (0, 500)]);
    assert_eq!(reversed_entries, vec![(0, 500), (500, 0)]);
    assert_eq!(
        household_events::table
            .filter(household_events::entity_id.eq(purchase_id))
            .count()
            .get_result::<i64>(&mut *conn)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        purchases::table
            .find(closed_purchase_id)
            .select((purchases::review_status, purchases::revision))
            .first::<(String, i64)>(&mut *conn)
            .await
            .unwrap(),
        ("pending".to_owned(), 1)
    );
    assert_eq!(
        journals::table
            .filter(journals::source_id.eq(closed_purchase_id))
            .select(journals::id)
            .load::<Uuid>(&mut *conn)
            .await
            .unwrap(),
        vec![original_closed_journal_id]
    );
}
