use bookkeeping_postgres::settlement_query::live_outstanding;
use cross_context_application::financial_mutations::{
    FinancialMutationsHandler, RecordTransferCommand, TransferKind,
};
use cross_context_postgres::{
    financial_mutations::PostgresFinancialMutations,
    personal_transfer_revisions::{
        Change, Error, Kind, Replacement, Revise, Search, revise, search,
    },
};
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::{
    connect,
    schema::public::{journal_entries, ledger_entries, settlement_adjustments, transfers},
};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn explicit_gift_correction_and_advance_cancellation_change_effective_settlement_once() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households(id, name) VALUES
            ('00000000-0000-0000-0000-000000000001', 'Shared household'),
            ('00000000-0000-0000-0000-000000000002', 'Other household');
         INSERT INTO members(id, oidc_subject, display_name) VALUES
            ('00000000-0000-0000-0000-000000000011', 'one', 'Owner'),
            ('00000000-0000-0000-0000-000000000012', 'two', 'Member'),
            ('00000000-0000-0000-0000-000000000013', 'other', 'Other owner');
         INSERT INTO household_members(household_id, member_id, role) VALUES
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011', 'OWNER'),
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000012', 'MEMBER'),
            ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000013', 'OWNER');",
    ).await.unwrap();

    let household_id = Uuid::from_u128(1);
    let owner = Uuid::from_u128(0x11);
    let member = Uuid::from_u128(0x12);
    let occurred_at = "2026-12-01T04:00:00Z".parse().unwrap();
    let as_of = "2026-12-31T14:00:00Z".parse().unwrap();
    let money = PostgresFinancialMutations::new(pool.clone());
    let create_gift = RecordTransferCommand {
        household_id,
        actor_id: owner,
        from_member_id: owner,
        to_member_id: member,
        kind: TransferKind::Gift,
        payment_account_id: None,
        destination_account_id: None,
        amount_yen: 1000,
        occurred_at,
        description: "Original gift".to_owned(),
        idempotency_key: "gift".to_owned(),
        source_document_id: None,
        source_reference: None,
        source_account_id: None,
        request_fingerprint: [1; 32],
    };
    let gift_entry = money
        .record_transfer(create_gift.clone())
        .await
        .unwrap()
        .ledger_entry_id;
    let advance_entry = money
        .record_transfer(RecordTransferCommand {
            kind: TransferKind::Advance,
            amount_yen: 300,
            idempotency_key: "advance".to_owned(),
            request_fingerprint: [2; 32],
            ..create_gift.clone()
        })
        .await
        .unwrap()
        .ledger_entry_id;
    let (gift, gift_journal): (Uuid, Uuid) = ledger_entries::table
        .find(gift_entry)
        .select((ledger_entries::source_id, ledger_entries::journal_id))
        .first(&mut conn)
        .await
        .unwrap();
    let advance: Uuid = ledger_entries::table
        .find(advance_entry)
        .select(ledger_entries::source_id)
        .first(&mut conn)
        .await
        .unwrap();

    let list = |include_cancelled| Search {
        household_id,
        actor_id: member,
        original_kind: Kind::Gift,
        from_member_id: Some(owner),
        to_member_id: Some(member),
        amount_yen: None,
        from: None,
        to: None,
        include_cancelled,
        before: None,
        limit: 51,
    };
    let initial = search(&pool, list(false)).await.unwrap();
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].id, gift);
    assert_eq!(initial[0].original_kind, "GIFT");
    assert!(initial[0].editable);
    assert_eq!(
        live_outstanding(&mut conn, household_id, as_of)
            .await
            .unwrap()
            .members[&owner.to_string()]
            .settled_yen,
        300,
    );

    let correct_gift = || Revise {
        household_id,
        actor_id: member,
        original_kind: None,
        transfer_id: gift,
        expected_revision: 1,
        idempotency_key: "gift-was-settlement".to_owned(),
        reason: "Confirmed this was settlement".to_owned(),
        change: Change::Update(Replacement {
            kind: Kind::Settlement,
            from_member_id: owner,
            to_member_id: member,
            amount_yen: 1500,
            occurred_at,
            description: "Actual settlement".to_owned(),
        }),
    };
    let (first, retry) = tokio::join!(revise(&pool, correct_gift()), revise(&pool, correct_gift()));
    let first = first.unwrap();
    let retry = retry.unwrap();
    assert_ne!(first.replayed, retry.replayed);
    assert_eq!(first.transfer.kind, "ADVANCE");
    assert_eq!(first.transfer.revision, 2);
    let live = live_outstanding(&mut conn, household_id, as_of)
        .await
        .unwrap();
    assert_eq!(live.members[&owner.to_string()].settled_yen, 1800);
    assert_eq!(live.members[&member.to_string()].settled_yen, -1800);

    let cancel_advance = || Revise {
        transfer_id: advance,
        original_kind: Some(Kind::Settlement),
        idempotency_key: "cancel-advance".to_owned(),
        reason: "Duplicate advance".to_owned(),
        change: Change::Cancel,
        ..correct_gift()
    };
    assert!(matches!(
        revise(
            &pool,
            Revise {
                household_id: Uuid::from_u128(2),
                actor_id: Uuid::from_u128(0x13),
                ..cancel_advance()
            }
        )
        .await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        revise(
            &pool,
            Revise {
                expected_revision: 2,
                ..cancel_advance()
            }
        )
        .await,
        Err(Error::Conflict)
    ));
    assert!(!revise(&pool, cancel_advance()).await.unwrap().replayed);
    assert!(revise(&pool, cancel_advance()).await.unwrap().replayed);
    assert_eq!(
        live_outstanding(&mut conn, household_id, as_of)
            .await
            .unwrap()
            .members[&owner.to_string()]
            .settled_yen,
        1500,
    );
    let cancel_gift = Revise {
        expected_revision: 2,
        idempotency_key: "cancel-gift".to_owned(),
        reason: "Wrong transaction".to_owned(),
        change: Change::Cancel,
        ..correct_gift()
    };
    revise(&pool, cancel_gift).await.unwrap();
    assert!(search(&pool, list(false)).await.unwrap().is_empty());
    let cancelled = search(&pool, list(true)).await.unwrap();
    assert_eq!(cancelled[0].state, "cancelled");
    assert!(
        live_outstanding(&mut conn, household_id, as_of)
            .await
            .unwrap()
            .members
            .values()
            .all(|member| member.settled_yen == 0)
    );
    let original: (String, i64) = transfers::table
        .find(gift)
        .select((transfers::kind, transfers::amount_yen))
        .first(&mut conn)
        .await
        .unwrap();
    assert_eq!(original, ("GIFT".to_owned(), 1000));
    assert_eq!(
        journal_entries::table
            .filter(journal_entries::journal_id.eq(gift_journal))
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        settlement_adjustments::table
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        money
            .record_transfer(create_gift)
            .await
            .unwrap()
            .ledger_entry_id,
        gift_entry
    );
}
