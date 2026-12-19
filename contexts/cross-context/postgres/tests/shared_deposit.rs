use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_domain::funding_record::RecordFundingError;
use cross_context_application::{
    financial_mutations::{
        FinancialMutationError, FinancialMutationsHandler, RecordTransferCommand, TransferKind,
    },
    funding_mutation::{FundingMutationHandler, RecordSharedDeposit},
};
use cross_context_postgres::{
    financial_mutations::PostgresFinancialMutations,
    funding_mutation::PostgresFundingMutationHandler,
    shared_deposit_revisions::{Change, Error, Replacement, Revise, Search, revise, search},
};
use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Nullable, Text, Uuid as SqlUuid},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::connect;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[derive(QueryableByName)]
struct DepositCount {
    #[diesel(sql_type = BigInt)]
    records: i64,
}

#[derive(QueryableByName)]
struct DepositNote {
    #[diesel(sql_type = Nullable<Text>)]
    description: Option<String>,
}

#[tokio::test]
async fn deposit_retries_are_exact_and_household_scoped_without_pool_setup() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households(id, name) VALUES
            ('00000000-0000-0000-0000-000000000001', 'First'),
            ('00000000-0000-0000-0000-000000000002', 'Second');
        INSERT INTO members(id, oidc_subject, display_name) VALUES
            ('00000000-0000-0000-0000-000000000010', 'one', 'First member'),
            ('00000000-0000-0000-0000-000000000011', 'two', 'Second member'),
            ('00000000-0000-0000-0000-000000000012', 'three', 'Co-member');
        INSERT INTO household_members(household_id, member_id, role) VALUES
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER'),
            ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000011', 'OWNER'),
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000012', 'MEMBER');",
    ).await.unwrap();

    let handler = PostgresFundingMutationHandler::new(pool.clone());
    let command = RecordSharedDeposit {
        household_id: Uuid::from_u128(1),
        actor_id: Uuid::from_u128(0x10),
        member_id: Uuid::from_u128(0x10),
        amount_yen: 2500,
        occurred_at: "2026-11-30T15:00:00Z".parse().unwrap(),
        idempotency_key: "test-deposit".into(),
        description: Some("  共用口座への入金  ".into()),
    };
    let (first, second) = tokio::join!(
        handler.record_shared_deposit(command.clone()),
        handler.record_shared_deposit(command.clone()),
    );
    let id = first.unwrap();
    assert_eq!(second.unwrap(), id);
    let deposit = sql_query("SELECT description FROM shared_deposits WHERE id = $1")
        .bind::<SqlUuid, _>(id)
        .get_result::<DepositNote>(&mut conn)
        .await
        .unwrap();
    assert_eq!(deposit.description.as_deref(), Some("共用口座への入金"));
    let retry = RecordSharedDeposit {
        description: deposit.description,
        ..command.clone()
    };
    assert_eq!(handler.record_shared_deposit(retry).await.unwrap(), id);
    for changed in [None, Some("別の備考".to_owned())] {
        assert!(matches!(
            handler
                .record_shared_deposit(RecordSharedDeposit {
                    description: changed,
                    ..command.clone()
                })
                .await,
            Err(WorkflowFailure::Conflict)
        ));
    }
    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                member_id: Uuid::from_u128(0x11),
                idempotency_key: "other-member".into(),
                ..command.clone()
            })
            .await,
        Err(WorkflowFailure::NotFound)
    ));
    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                household_id: Uuid::from_u128(2),
                ..command.clone()
            })
            .await,
        Err(WorkflowFailure::NotFound)
    ));
    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                amount_yen: 2600,
                ..command.clone()
            })
            .await,
        Err(WorkflowFailure::Conflict)
    ));

    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                occurred_at: "2099-01-01T00:00:00Z".parse().unwrap(),
                idempotency_key: "future-deposit".into(),
                ..command.clone()
            })
            .await,
        Err(WorkflowFailure::Decision(
            RecordFundingError::InvalidIdentifier
        ))
    ));

    let financial = PostgresFinancialMutations::new(pool.clone());
    let transfer = RecordTransferCommand {
        household_id: command.household_id,
        actor_id: command.actor_id,
        from_member_id: command.member_id,
        to_member_id: Uuid::from_u128(0x12),
        kind: TransferKind::Advance,
        payment_account_id: None,
        destination_account_id: None,
        amount_yen: command.amount_yen,
        occurred_at: command.occurred_at,
        description: "Settlement".to_owned(),
        idempotency_key: command.idempotency_key.clone(),
        source_document_id: None,
        source_reference: None,
        source_account_id: None,
        request_fingerprint: [1; 32],
    };
    assert_eq!(
        financial.record_transfer(transfer.clone()).await,
        Err(FinancialMutationError::Conflict)
    );

    let transfer = RecordTransferCommand {
        idempotency_key: "other-transfer".into(),
        ..transfer
    };
    let receipt = financial.record_transfer(transfer.clone()).await.unwrap();
    assert_eq!(
        financial.record_transfer(transfer.clone()).await.unwrap(),
        receipt
    );
    let gift = RecordTransferCommand {
        kind: TransferKind::Gift,
        amount_yen: 400,
        idempotency_key: "actual-gift".into(),
        request_fingerprint: [2; 32],
        ..transfer.clone()
    };
    financial.record_transfer(gift).await.unwrap();
    let opposite = RecordTransferCommand {
        from_member_id: transfer.to_member_id,
        to_member_id: transfer.from_member_id,
        amount_yen: 700,
        idempotency_key: "opposite-direction-settlement".into(),
        request_fingerprint: [3; 32],
        ..transfer.clone()
    };
    financial.record_transfer(opposite).await.unwrap();
    let prior_gift_replayed_as_settlement = RecordTransferCommand {
        idempotency_key: "actual-gift".into(),
        amount_yen: 400,
        ..transfer
    };
    assert_eq!(
        financial
            .record_transfer(prior_gift_replayed_as_settlement)
            .await,
        Err(FinancialMutationError::Conflict)
    );
    let outstanding = bookkeeping_postgres::settlement_query::live_outstanding(
        &mut conn,
        command.household_id,
        "2026-12-19T00:00:00Z".parse().unwrap(),
    )
    .await
    .unwrap();
    let sender = &outstanding.members[&command.member_id.to_string()];
    let recipient = &outstanding.members[&Uuid::from_u128(0x12).to_string()];
    assert_eq!((sender.settled_yen, recipient.settled_yen), (1800, -1800));
    assert_eq!((sender.net_yen, recipient.net_yen), (4300, -1800));
    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                idempotency_key: "other-transfer".into(),
                ..command.clone()
            })
            .await,
        Err(WorkflowFailure::Conflict)
    ));

    let as_of = "2026-12-19T00:00:00Z".parse().unwrap();
    let live_before = bookkeeping_postgres::settlement_query::live_outstanding(
        &mut conn,
        command.household_id,
        as_of,
    )
    .await
    .unwrap();
    assert_eq!(live_before.shared_deposits_yen, 2500);
    let listing = |include_cancelled| Search {
        household_id: command.household_id,
        actor_id: Uuid::from_u128(0x12),
        member_id: None,
        amount_yen: None,
        from: None,
        to: None,
        include_cancelled,
        before: None,
        limit: 51,
    };
    assert_eq!(search(&pool, listing(false)).await.unwrap()[0].revision, 1);
    assert!(matches!(
        search(
            &pool,
            Search {
                actor_id: Uuid::from_u128(0x11),
                ..listing(false)
            }
        )
        .await,
        Err(Error::NotFound)
    ));

    let correction = || Revise {
        household_id: command.household_id,
        actor_id: Uuid::from_u128(0x12),
        deposit_id: id,
        expected_revision: 1,
        idempotency_key: "correct-deposit".into(),
        reason: "Actual transfer amount and sender".into(),
        change: Change::Update(Replacement {
            member_id: Uuid::from_u128(0x12),
            amount_yen: 6000,
            occurred_at: "2026-12-02T03:00:00Z".parse().unwrap(),
            description: None,
        }),
    };
    let (first, retry) = tokio::join!(revise(&pool, correction()), revise(&pool, correction()));
    let first = first.unwrap();
    let retry = retry.unwrap();
    assert_ne!(first.replayed, retry.replayed);
    assert_eq!(first.deposit.revision, 2);
    assert_eq!(retry.deposit.revision, 2);
    assert_eq!(first.deposit.description, None);
    assert_eq!(
        search(&pool, listing(false)).await.unwrap()[0].member_id,
        Uuid::from_u128(0x12),
    );
    assert_eq!(
        handler
            .record_shared_deposit(command.clone())
            .await
            .unwrap(),
        id
    );
    let live_corrected = bookkeeping_postgres::settlement_query::live_outstanding(
        &mut conn,
        command.household_id,
        as_of,
    )
    .await
    .unwrap();
    assert_eq!(live_corrected.shared_deposits_yen, 6000);
    assert_eq!(
        live_corrected.members[&Uuid::from_u128(0x12).to_string()].shared_deposits_yen,
        6000
    );
    assert!(matches!(
        revise(
            &pool,
            Revise {
                reason: "Different request".into(),
                ..correction()
            }
        )
        .await,
        Err(Error::Conflict)
    ));

    let cancellation = || Revise {
        expected_revision: 2,
        idempotency_key: "cancel-deposit".into(),
        reason: "Duplicate entry".into(),
        change: Change::Cancel,
        ..correction()
    };
    assert!(matches!(
        revise(
            &pool,
            Revise {
                expected_revision: 1,
                ..cancellation()
            }
        )
        .await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        revise(
            &pool,
            Revise {
                household_id: Uuid::from_u128(2),
                actor_id: Uuid::from_u128(0x11),
                ..cancellation()
            }
        )
        .await,
        Err(Error::NotFound)
    ));
    assert!(!revise(&pool, cancellation()).await.unwrap().replayed);
    assert!(revise(&pool, cancellation()).await.unwrap().replayed);
    assert!(search(&pool, listing(false)).await.unwrap().is_empty());
    let cancelled = search(&pool, listing(true)).await.unwrap();
    assert_eq!(cancelled[0].state, "cancelled");
    assert_eq!(cancelled[0].revision, 3);
    let live_cancelled = bookkeeping_postgres::settlement_query::live_outstanding(
        &mut conn,
        command.household_id,
        as_of,
    )
    .await
    .unwrap();
    assert_eq!(live_cancelled.shared_deposits_yen, 0);
    let audited: DepositCount = sql_query(
        "SELECT count(*) AS records FROM household_events
         WHERE household_id = $1 AND entity_id = $2
           AND event_type IN ('funding.updated', 'funding.cancelled')",
    )
    .bind::<SqlUuid, _>(command.household_id)
    .bind::<SqlUuid, _>(id)
    .get_result(&mut conn)
    .await
    .unwrap();
    assert_eq!(audited.records, 2);

    conn.batch_execute(
        "UPDATE accounting_periods
         SET status = 'CLOSED',
             closed_by = '00000000-0000-0000-0000-000000000010',
             closed_at = '2027-01-01T00:00:00Z'
         WHERE household_id = '00000000-0000-0000-0000-000000000001'
           AND period_start = '2026-12-01'",
    )
    .await
    .unwrap();
    assert_eq!(
        handler
            .record_shared_deposit(command.clone())
            .await
            .unwrap(),
        id
    );
    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                idempotency_key: "new-after-close".into(),
                ..command
            })
            .await,
        Err(WorkflowFailure::Decision(
            RecordFundingError::AccountingPeriodClosed
        ))
    ));
    let count: DepositCount = sql_query("SELECT count(*) AS records FROM shared_deposits")
        .get_result(&mut conn)
        .await
        .unwrap();
    assert_eq!(count.records, 1);
    let events: DepositCount = sql_query(
        "SELECT count(*) AS records FROM household_events
         WHERE household_id = $1 AND entity_id = $2 AND event_type = 'funding.recorded'",
    )
    .bind::<SqlUuid, _>(Uuid::from_u128(1))
    .bind::<SqlUuid, _>(id)
    .get_result(&mut conn)
    .await
    .unwrap();
    assert_eq!(events.records, 1);
    drop(conn);
    postgres.terminate().await.unwrap();
}

#[tokio::test]
async fn a_shared_deposit_clears_the_payer_shortfall_without_erasing_the_other_members_credit() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES (lpad('1', 32, '0')::uuid, 'Test');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
           (lpad('10', 32, '0')::uuid, 'a', 'A'),
           (lpad('11', 32, '0')::uuid, 'b', 'B');
         INSERT INTO household_members (household_id, member_id, role) VALUES
           (lpad('1', 32, '0')::uuid, lpad('10', 32, '0')::uuid, 'OWNER'),
           (lpad('1', 32, '0')::uuid, lpad('11', 32, '0')::uuid, 'MEMBER');
         INSERT INTO purchases
            (id, household_id, occurred_at, merchant, status, revision, allocation_rule_version,
             created_by, review_status)
         SELECT lpad(id, 32, '0')::uuid, lpad('1', 32, '0')::uuid,
            '2026-10-02T00:00:00Z', 'Market', 'POSTED', 1, 0,
            lpad('10', 32, '0')::uuid, 'confirmed'
         FROM (VALUES ('20'), ('21')) AS purchase(id);
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
         SELECT lpad(id, 32, '0')::uuid, lpad('1', 32, '0')::uuid,
            lpad(purchase, 32, '0')::uuid, 'Item', amount
         FROM (VALUES ('30','20',1000), ('31','21',500)) AS item(id, purchase, amount);
         INSERT INTO purchase_payers (purchase_id, household_id, kind, member_id) VALUES
           (lpad('20', 32, '0')::uuid, lpad('1', 32, '0')::uuid, 'MEMBER', lpad('10', 32, '0')::uuid),
           (lpad('21', 32, '0')::uuid, lpad('1', 32, '0')::uuid, 'SHARED', NULL);
         INSERT INTO purchase_item_member_allocations
            (household_id, purchase_id, item_id, member_id, weight, amount_yen)
         SELECT lpad('1', 32, '0')::uuid, lpad(purchase, 32, '0')::uuid, lpad(item, 32, '0')::uuid,
            lpad(member, 32, '0')::uuid, amount, amount
         FROM (VALUES ('20','30','10',400), ('20','30','11',600),
            ('21','31','10',300), ('21','31','11',200)) AS burden(purchase,item,member,amount);",
    )
    .await
    .unwrap();

    let (household, creditor, payer) = (
        Uuid::from_u128(1),
        Uuid::from_u128(0x10),
        Uuid::from_u128(0x11),
    );
    let handler = PostgresFundingMutationHandler::new(pool.clone());
    let command = |member_id, amount_yen, key: &str| RecordSharedDeposit {
        household_id: household,
        actor_id: creditor,
        member_id,
        amount_yen,
        occurred_at: "2026-10-02T00:00:00Z".parse().unwrap(),
        idempotency_key: key.into(),
        description: None,
    };
    handler
        .record_shared_deposit(command(creditor, 750, "before-a"))
        .await
        .unwrap();
    handler
        .record_shared_deposit(command(payer, 50, "before-b"))
        .await
        .unwrap();

    let as_of = "2026-10-03T00:00:00Z".parse().unwrap();
    let before =
        bookkeeping_postgres::settlement_query::live_outstanding(&mut conn, household, as_of)
            .await
            .unwrap();
    assert_eq!(before.members[&payer.to_string()].net_yen, -750);
    assert_eq!(before.members[&creditor.to_string()].net_yen, 1050);
    assert_eq!(before.shared_carry_yen, 300);

    handler
        .record_shared_deposit(command(payer, 750, "clear-shortfall"))
        .await
        .unwrap();
    let after =
        bookkeeping_postgres::settlement_query::live_outstanding(&mut conn, household, as_of)
            .await
            .unwrap();
    assert_eq!(after.members[&payer.to_string()].net_yen, 0);
    assert_eq!(
        after.members[&creditor.to_string()],
        before.members[&creditor.to_string()]
    );
    assert_eq!(after.shared_carry_yen, 1050);
    drop(conn);
    postgres.terminate().await.unwrap();
}
