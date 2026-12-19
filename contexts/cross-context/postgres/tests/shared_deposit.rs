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
    assert_eq!(financial.record_transfer(transfer).await.unwrap(), receipt);
    assert!(matches!(
        handler
            .record_shared_deposit(RecordSharedDeposit {
                idempotency_key: "other-transfer".into(),
                ..command.clone()
            })
            .await,
        Err(WorkflowFailure::Conflict)
    ));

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
