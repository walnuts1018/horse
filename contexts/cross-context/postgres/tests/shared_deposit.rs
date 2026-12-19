use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_domain::funding_record::RecordFundingError;
use cross_context_application::funding_mutation::{FundingMutationHandler, RecordSharedDeposit};
use cross_context_postgres::funding_mutation::PostgresFundingMutationHandler;
use diesel::{QueryableByName, sql_query, sql_types::BigInt};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::connect;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[derive(QueryableByName)]
struct DepositCount {
    #[diesel(sql_type = BigInt)]
    records: i64,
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
            ('00000000-0000-0000-0000-000000000011', 'two', 'Second member');
        INSERT INTO household_members(household_id, member_id, role) VALUES
            ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010', 'OWNER'),
            ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000011', 'OWNER');",
    ).await.unwrap();

    let handler = PostgresFundingMutationHandler::new(pool.clone());
    let command = RecordSharedDeposit {
        household_id: Uuid::from_u128(1),
        actor_id: Uuid::from_u128(0x10),
        member_id: Uuid::from_u128(0x10),
        amount_yen: 2500,
        occurred_at: "2026-11-30T15:00:00Z".parse().unwrap(),
        idempotency_key: "test-deposit".into(),
    };
    let (first, second) = tokio::join!(
        handler.record_shared_deposit(command.clone()),
        handler.record_shared_deposit(command.clone()),
    );
    let id = first.unwrap();
    assert_eq!(second.unwrap(), id);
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

    conn.batch_execute(
        "INSERT INTO accounting_periods(household_id, period_start, status, closed_by, closed_at)
         VALUES ('00000000-0000-0000-0000-000000000001', '2026-12-01', 'CLOSED',
                 '00000000-0000-0000-0000-000000000010', '2027-01-01T00:00:00Z')",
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
    drop(conn);
    postgres.terminate().await.unwrap();
}
