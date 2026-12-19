use bookkeeping_application::{
    monthly_spending_query::MonthlySpendingQueryError,
    purchase_search_query::{
        PurchaseAmountTarget, PurchaseSearchFilter, PurchaseSearchQuery, PurchaseSpendingScope,
    },
};
use bookkeeping_postgres::monthly_spending_query::{
    monthly_category_spending_scoped, monthly_spending_coverage,
};
use chrono::{TimeZone, Utc};
use cross_context_postgres::purchase_search_query::PostgresPurchaseSearchQuery;
use diesel_async::SimpleAsyncConnection;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn chart_and_ledger_use_the_same_jst_category_facts() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        r#"
        INSERT INTO households(id, name)
            VALUES ('00000000-0000-0000-0000-000000000001','Spending scope');
        INSERT INTO members(id, oidc_subject, display_name)
            VALUES ('00000000-0000-0000-0000-000000000002','actor','Actor');
        INSERT INTO household_members(household_id, member_id, role)
            VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER');
        INSERT INTO categories(id, household_id, name) VALUES
            ('00000000-0000-0000-0000-000000000003','00000000-0000-0000-0000-000000000001','Food'),
            ('00000000-0000-0000-0000-000000000004','00000000-0000-0000-0000-000000000001','Other');
        INSERT INTO purchases(id, household_id, occurred_at, created_by, status, review_status, allocation_rule_version, merchant)
        SELECT id::uuid,'00000000-0000-0000-0000-000000000001',occurred_at::timestamptz,
            '00000000-0000-0000-0000-000000000002',status,review_status,1,id
        FROM (VALUES
            ('00000000-0000-0000-0000-000000000010','2026-04-30T14:59:59Z','POSTED','confirmed'),
            ('00000000-0000-0000-0000-000000000011','2026-04-30T15:00:00Z','POSTED','confirmed'),
            ('00000000-0000-0000-0000-000000000012','2026-05-12T00:00:00Z','DRAFT','pending'),
            ('00000000-0000-0000-0000-000000000013','2026-05-12T00:00:00Z','DRAFT','rejected'),
            ('00000000-0000-0000-0000-000000000014','2026-05-21T00:00:00Z','POSTED','confirmed'),
            ('00000000-0000-0000-0000-000000000015','2026-05-21T00:00:00Z','DRAFT','pending'),
            ('00000000-0000-0000-0000-000000000016','2026-05-21T00:00:00Z','DRAFT','confirmed')
        ) fixture(id,occurred_at,status,review_status);
        INSERT INTO purchase_items(id, household_id, purchase_id, category_id, amount_yen, name)
        SELECT id::uuid,'00000000-0000-0000-0000-000000000001',purchase_id::uuid,category_id::uuid,amount,'Item'
        FROM (VALUES
            ('00000000-0000-0000-0000-000000000020','00000000-0000-0000-0000-000000000010','00000000-0000-0000-0000-000000000003',999),
            ('00000000-0000-0000-0000-000000000021','00000000-0000-0000-0000-000000000011','00000000-0000-0000-0000-000000000003',1000),
            ('00000000-0000-0000-0000-000000000022','00000000-0000-0000-0000-000000000011','00000000-0000-0000-0000-000000000003',-250),
            ('00000000-0000-0000-0000-000000000023','00000000-0000-0000-0000-000000000012','00000000-0000-0000-0000-000000000003',400),
            ('00000000-0000-0000-0000-000000000024','00000000-0000-0000-0000-000000000012',NULL,-100),
            ('00000000-0000-0000-0000-000000000025','00000000-0000-0000-0000-000000000013','00000000-0000-0000-0000-000000000003',7777),
            ('00000000-0000-0000-0000-000000000026','00000000-0000-0000-0000-000000000014','00000000-0000-0000-0000-000000000003',100),
            ('00000000-0000-0000-0000-000000000027','00000000-0000-0000-0000-000000000014','00000000-0000-0000-0000-000000000004',50),
            ('00000000-0000-0000-0000-000000000028','00000000-0000-0000-0000-000000000016','00000000-0000-0000-0000-000000000003',9999)
        ) fixture(id,purchase_id,category_id,amount);
        INSERT INTO recorded_purchase_adjustments(id, operation_id, household_id, purchase_id, occurred_at,
            payer_kind, amount_delta_yen, reason, created_by)
        VALUES ('00000000-0000-0000-0000-000000000030','00000000-0000-0000-0000-000000000031',
                '00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000014',
                '2026-06-10T00:00:00Z','SHARED',-75,'Whole purchase correction',
                '00000000-0000-0000-0000-000000000002');
        "#,
    ).await.unwrap();
    let id = Uuid::from_u128;
    let (household, actor, food) = (id(1), id(2), id(3));
    let chart = |include_pending| {
        monthly_category_spending_scoped(
            &pool,
            actor,
            household,
            "2026-05",
            "2026-05",
            include_pending,
        )
    };
    let confirmed = chart(false).await.unwrap();
    let including_pending = chart(true).await.unwrap();
    let category_amounts = |rows: &[bookkeeping_application::monthly_spending_query::MonthlyCategorySpendingProjection], category| {
        let row = rows.iter().find(|row| row.category_id == category).unwrap();
        (row.amount_yen, row.expense_yen, row.refund_yen)
    };
    assert_eq!(category_amounts(&confirmed, Some(food)), (850, 1100, 250));
    assert_eq!(
        category_amounts(&including_pending, Some(food)),
        (1250, 1500, 250)
    );
    assert_eq!(category_amounts(&confirmed, None), (-75, 0, 75));
    assert_eq!(category_amounts(&including_pending, None), (-175, 0, 175));
    let coverage = monthly_spending_coverage(&pool, actor, household, "2026-05", "2026-05")
        .await
        .unwrap();
    assert_eq!(coverage.len(), 1);
    assert_eq!(coverage[0].pending_without_items_count, 1);
    assert!(matches!(
        monthly_category_spending_scoped(&pool, id(99), household, "2026-05", "2026-05", true)
            .await,
        Err(MonthlySpendingQueryError::HouseholdNotFound)
    ));

    drop(conn);
    let purchases = PostgresPurchaseSearchQuery::new(pool);
    for (scope, ids) in [
        (PurchaseSpendingScope::Confirmed, vec![id(0x14)]),
        (
            PurchaseSpendingScope::IncludingPending,
            vec![id(0x14), id(0x12)],
        ),
    ] {
        let page = purchases
            .query(
                actor,
                PurchaseSearchFilter {
                    household_id: household,
                    own_confirmed_manual: false,
                    from: Some(Utc.with_ymd_and_hms(2026, 4, 30, 15, 0, 0).unwrap()),
                    to: Some(Utc.with_ymd_and_hms(2026, 5, 31, 15, 0, 0).unwrap()),
                    origin: None,
                    status: None,
                    review_status: None,
                    spending_scope: Some(scope),
                    has_evidence: None,
                    search: None,
                    reporting_merchant: None,
                    category_id: None,
                    uncategorized: true,
                    tag_id: None,
                    payment_account_id: None,
                    pool_id: None,
                    payer: None,
                    allocation_member_id: None,
                    source_kind: None,
                    pending_reason: None,
                    minimum_amount: None,
                    maximum_amount: None,
                    amount_target: PurchaseAmountTarget::Purchase,
                    highest_amount_first: false,
                },
                None,
                None,
                Some(20),
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            page.rows.into_iter().map(|row| row.id).collect::<Vec<_>>(),
            ids
        );
    }
}
