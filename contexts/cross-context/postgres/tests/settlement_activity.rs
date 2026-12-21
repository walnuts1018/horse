use cross_context_application::settlement_workflow::{
    ActivityKind, ActivitySource, SettlementActivityFailure, SettlementActivityQuery,
    SettlementWorkflow,
};
use cross_context_postgres::settlement_workflow::PostgresSettlementWorkflow;
use diesel_async::SimpleAsyncConnection;
use horse_postgres_common::connect;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn timeline_reads_latest_actual_rows_and_stably_paginates_tied_sources() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = connect(postgres.connection_url()).await.unwrap();
    pool.get()
        .await
        .unwrap()
        .batch_execute(include_str!("settlement_activity_fixture.sql"))
        .await
        .unwrap();
    let workflow = PostgresSettlementWorkflow::new(pool);
    let query = || SettlementActivityQuery {
        actor_id: Uuid::from_u128(0x10),
        household_id: Uuid::from_u128(1),
        kinds: vec![],
        member_id: None,
        include_cancelled: true,
        filters: Default::default(),
        after: None,
        first: 4,
    };
    let page = workflow.activity(query()).await.unwrap();
    assert!(page.has_next_page);
    assert_eq!(
        page.rows.iter().map(|row| row.kind).collect::<Vec<_>>(),
        [
            ActivityKind::Gift,
            ActivityKind::SettlementTransfer,
            ActivityKind::Repayment,
            ActivityKind::SharedDeposit,
        ]
    );
    assert!(page.rows[0].cancelled);
    assert!(!page.rows[0].editable);
    assert!(!page.rows[0].affects_settlement);
    let cancellations = workflow
        .activity(SettlementActivityQuery {
            filters: cross_context_application::settlement_workflow::SettlementActivityFilters {
                cancelled: Some(true),
                ..Default::default()
            },
            first: 1,
            ..query()
        })
        .await
        .unwrap();
    assert!(!cancellations.has_next_page);
    assert_eq!(cancellations.rows.len(), 1);
    assert_eq!(cancellations.rows[0].position, page.rows[0].position);
    let transfer = &page.rows[1];
    assert_eq!(transfer.revision, 2);
    assert_eq!(transfer.amount_yen, 1700);
    assert_eq!(transfer.from_member_id, Uuid::from_u128(0x11));
    assert_eq!(transfer.to_member_name.as_deref(), Some("First"));
    assert_eq!(transfer.description.as_deref(), Some("Latest settlement"));
    assert!(transfer.affects_settlement);
    let old_deposit = &page.rows[3];
    assert_eq!(old_deposit.position.source, ActivitySource::LegacyFunding);
    assert_eq!(old_deposit.amount_yen, 1000);
    assert!(!old_deposit.editable);

    let next = workflow
        .activity(SettlementActivityQuery {
            after: Some(old_deposit.position),
            ..query()
        })
        .await
        .unwrap();
    assert!(!next.has_next_page);
    assert_eq!(next.rows.len(), 2);
    let deposit = &next.rows[0];
    assert_eq!(deposit.position.source, ActivitySource::Deposit);
    assert_eq!(deposit.position.id, old_deposit.position.id);
    assert_eq!(
        deposit.position.occurred_at,
        old_deposit.position.occurred_at
    );
    assert_eq!(deposit.amount_yen, 2500);
    assert_eq!(deposit.revision, 2);
    assert_eq!(deposit.from_member_name, "Second");
    assert!(deposit.affects_settlement);
    assert_eq!(next.rows[1].kind, ActivityKind::Loan);

    let filtered = workflow
        .activity(SettlementActivityQuery {
            kinds: vec![ActivityKind::SharedDeposit, ActivityKind::Gift],
            member_id: Some(Uuid::from_u128(0x11)),
            include_cancelled: false,
            ..query()
        })
        .await
        .unwrap();
    assert_eq!(filtered.rows.len(), 1);
    assert_eq!(filtered.rows[0].position, deposit.position);

    let searched = workflow
        .activity(SettlementActivityQuery {
            filters: cross_context_application::settlement_workflow::SettlementActivityFilters {
                from_member_id: Some(Uuid::from_u128(0x11)),
                to_member_id: Some(Uuid::from_u128(0x10)),
                from: Some(transfer.position.occurred_at),
                before: Some(transfer.position.occurred_at + chrono::TimeDelta::seconds(1)),
                amount_yen: Some(1700),
                ..Default::default()
            },
            include_cancelled: false,
            first: 1,
            ..query()
        })
        .await
        .unwrap();
    assert!(!searched.has_next_page);
    assert_eq!(searched.rows.len(), 1);
    assert_eq!(searched.rows[0].position, transfer.position);

    assert!(matches!(
        workflow
            .activity(SettlementActivityQuery {
                actor_id: Uuid::from_u128(0x12),
                ..query()
            })
            .await,
        Err(SettlementActivityFailure::NotFound)
    ));
    postgres.terminate().await.unwrap();
}
