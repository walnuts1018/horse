use bookkeeping_domain::{
    PurchaseId,
    purchase_commands::{
        AllocationRuleVersion, CreatePurchaseDecision, DatePrecision, PurchaseOccurredAt,
        PurchaseOrigin,
    },
};
use bookkeeping_postgres::create_purchase::{
    PersistPurchaseSourceEvidence, PurchaseCreationCrossContext,
};
use cross_context_postgres::{
    purchase_creation_context::PurchaseCreationContext,
    statement_refund_correction_query::{
        StatementRefundCorrectionQueryError, load_statement_refund_corrections,
    },
};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::{connect, schema::public::evidence_links};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn retired_extraction_keeps_statement_rows_and_receipt_originals_usable() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        r#"
        INSERT INTO households(id, name) VALUES
            ('00000000-0000-0000-0000-000000000001', 'Household');
        INSERT INTO members(id, oidc_subject, display_name) VALUES
            ('00000000-0000-0000-0000-000000000002', 'owner', 'Owner');
        INSERT INTO household_members(household_id, member_id, role) VALUES
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER');
        INSERT INTO source_documents(id, household_id, sha256, object_key, mime_type, source_kind, created_by)
        VALUES
            ('00000000-0000-0000-0000-000000000003', '00000000-0000-0000-0000-000000000001',
             repeat('a',64), 'household/originals/card', 'application/pdf', 'card',
             '00000000-0000-0000-0000-000000000002'),
            ('00000000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000001',
             repeat('b',64), 'household/originals/receipt', 'image/jpeg', 'receipt',
             '00000000-0000-0000-0000-000000000002');
        INSERT INTO source_observations(id,household_id,source_document_id,source_hash,source_kind,
            transaction_kind,source_reference,raw_observation) VALUES
            ('00000000-0000-0000-0000-000000000005', '00000000-0000-0000-0000-000000000001',
             '00000000-0000-0000-0000-000000000003', repeat('a',64), 'card','REFUND','row:1',
             '{"sourceReference":"row:1","kind":"REFUND","occurredAt":"2026-12-20T00:00:00Z",
               "merchant":"Market","amount":-800}'),
            ('00000000-0000-0000-0000-000000000006', '00000000-0000-0000-0000-000000000001',
             '00000000-0000-0000-0000-000000000003', repeat('a',64), 'card','CARD_PURCHASE','row:2',
             '{"sourceReference":"row:2","kind":"CARD_PURCHASE","occurredAt":"2026-12-20T00:00:00Z",
               "merchant":"Bakery","amount":1200}'),
            ('00000000-0000-0000-0000-000000000007', '00000000-0000-0000-0000-000000000001',
             '00000000-0000-0000-0000-000000000004', repeat('b',64), 'receipt','RECEIPT_PURCHASE','',
             '{"sourceReference":"","transactionKind":"RECEIPT_PURCHASE","merchant":"Market","amount":800}');
        INSERT INTO purchases(id,household_id,occurred_at,merchant,status,created_by,allocation_rule_version)
        VALUES ('00000000-0000-0000-0000-000000000008','00000000-0000-0000-0000-000000000001',
                '2026-12-20T00:00:00Z','Market','DRAFT','00000000-0000-0000-0000-000000000002',1);
        "#,
    )
    .await
    .unwrap();
    let household_id = Uuid::from_u128(1);
    let actor_id = Uuid::from_u128(2);
    let statement_id = Uuid::from_u128(3);
    let receipt_id = Uuid::from_u128(4);
    let purchase_id = Uuid::from_u128(8);

    let refund =
        load_statement_refund_corrections(&pool, household_id, statement_id, "row:1", None, None)
            .await
            .unwrap();
    assert!(refund.edges.is_empty());
    assert!(matches!(
        load_statement_refund_corrections(&pool, household_id, statement_id, "row:2", None, None)
            .await,
        Err(StatementRefundCorrectionQueryError::StatementNotFound)
    ));

    let decision = CreatePurchaseDecision {
        purchase_id: PurchaseId::new(purchase_id.to_string()).unwrap(),
        occurred_at: PurchaseOccurredAt::new(chrono::Utc::now()),
        date_precision: DatePrecision::DateOnly,
        merchant: "Market".into(),
        origin: PurchaseOrigin::Manual,
        allocation_rule_version: AllocationRuleVersion::new(1).unwrap(),
        source_document_id: None,
        source_reference: None,
        receipt_candidate_id: None,
        manual_amount_override_reason: None,
        items: Vec::new(),
        payments: Vec::new(),
    };
    PurchaseCreationContext
        .persist_source_evidence(
            &mut conn,
            PersistPurchaseSourceEvidence {
                household_id,
                source_document_id: receipt_id,
                source_reference: "",
                purchase_id,
                actor_id,
                decision: &decision,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        evidence_links::table
            .filter(evidence_links::household_id.eq(household_id))
            .filter(evidence_links::entity_id.eq(purchase_id))
            .select((evidence_links::source_document_id, evidence_links::item_id))
            .first::<(Uuid, Option<Uuid>)>(&mut conn)
            .await
            .unwrap(),
        (receipt_id, None),
    );
}
