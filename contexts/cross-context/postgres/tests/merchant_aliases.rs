use bookkeeping_application::purchase_search_query::{
    PurchaseAmountTarget, PurchaseSearchFilter, PurchaseSearchQuery, PurchaseSpendingScope,
};
use bookkeeping_postgres::merchant_aliases::{self, Error};
use cross_context_postgres::purchase_search_query::PostgresPurchaseSearchQuery;
use diesel_async::SimpleAsyncConnection;
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn explicit_store_aliases_join_search_and_spending_without_rewriting_original_names() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            r#"
            INSERT INTO households(id, name) VALUES
                ('00000000-0000-0000-0000-000000000001','Home'),
                ('00000000-0000-0000-0000-0000000000ff','Other');
            INSERT INTO members(id, oidc_subject, display_name) VALUES
                ('00000000-0000-0000-0000-000000000002','owner','Owner'),
                ('00000000-0000-0000-0000-000000000003','member','Member');
            INSERT INTO household_members(household_id, member_id, role) VALUES
                ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER'),
                ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000003','MEMBER'),
                ('00000000-0000-0000-0000-0000000000ff','00000000-0000-0000-0000-000000000002','OWNER');
            INSERT INTO purchases(id, household_id, occurred_at, created_by, status, review_status, allocation_rule_version, merchant)
            SELECT id::uuid, '00000000-0000-0000-0000-000000000001', '2026-04-30T15:00:00Z',
                   '00000000-0000-0000-0000-000000000002', status, review_status, 1, merchant
            FROM (VALUES
                ('00000000-0000-0000-0000-000000000010','POSTED','confirmed','Ｍ北店'),
                ('00000000-0000-0000-0000-000000000011','POSTED','confirmed','スーパー北口'),
                ('00000000-0000-0000-0000-000000000012','POSTED','confirmed','スーパー南口'),
                ('00000000-0000-0000-0000-000000000013','DRAFT','pending','Ｍ北店')
            ) fixtures(id,status,review_status,merchant);
            INSERT INTO purchases(id, household_id, occurred_at, created_by, status, review_status, allocation_rule_version, merchant)
            VALUES
                ('00000000-0000-0000-0000-000000000014','00000000-0000-0000-0000-000000000001','2026-04-30T14:59:59Z',
                 '00000000-0000-0000-0000-000000000002','POSTED','confirmed',1,'スーパー北口'),
                ('00000000-0000-0000-0000-000000000015','00000000-0000-0000-0000-000000000001','2026-05-01T00:00:00Z',
                 '00000000-0000-0000-0000-000000000002','POSTED','confirmed',1,'');
            INSERT INTO purchase_items(id, household_id, purchase_id, amount_yen, name)
            SELECT id::uuid,'00000000-0000-0000-0000-000000000001',purchase::uuid,amount,'Bread'
            FROM (VALUES
                ('00000000-0000-0000-0000-000000000020','00000000-0000-0000-0000-000000000010',100),
                ('00000000-0000-0000-0000-000000000021','00000000-0000-0000-0000-000000000011',200),
                ('00000000-0000-0000-0000-000000000022','00000000-0000-0000-0000-000000000012',50),
                ('00000000-0000-0000-0000-000000000023','00000000-0000-0000-0000-000000000013',-10),
                ('00000000-0000-0000-0000-000000000024','00000000-0000-0000-0000-000000000014',70),
                ('00000000-0000-0000-0000-000000000025','00000000-0000-0000-0000-000000000015',20)
            ) fixtures(id,purchase,amount);
            UPDATE purchase_items SET name = 'スーパー北口のパン'
            WHERE id = '00000000-0000-0000-0000-000000000022';
            "#,
        ).await.unwrap();
    }
    let id = Uuid::from_u128;
    let (household, owner, member, other) = (id(1), id(2), id(3), id(255));
    assert!(matches!(
        merchant_aliases::save(&pool, household, member, "Ｍ北店", "スーパー北口", None).await,
        Err(Error::Denied)
    ));
    merchant_aliases::save(&pool, household, owner, "Ｍ北店", "スーパー北口", None)
        .await
        .unwrap();
    merchant_aliases::save(&pool, other, owner, "Ｍ北店", "別の代表名", None)
        .await
        .unwrap();
    assert!(matches!(
        merchant_aliases::save(&pool, household, owner, "スーパー北口", "Third", None).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        merchant_aliases::save(&pool, household, owner, "Third", "Ｍ北店", None).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        merchant_aliases::remove(&pool, household, owner, "Ｍ北店", "Other").await,
        Err(Error::Stale)
    ));
    assert!(matches!(
        merchant_aliases::spending(&pool, other, member, "2026-05", true).await,
        Err(Error::Denied)
    ));
    for (pending, amount) in [(false, 300), (true, 290)] {
        let rows = merchant_aliases::spending(&pool, household, member, "2026-05", pending)
            .await
            .unwrap();
        assert_eq!(
            rows.into_iter()
                .map(|row| (row.name, row.amount_yen))
                .collect::<Vec<_>>(),
            vec![
                ("スーパー北口".into(), amount),
                ("スーパー南口".into(), 50),
                (String::new(), 20),
            ]
        );
    }
    let purchases = PostgresPurchaseSearchQuery::new(pool.clone());
    let from = "2026-04-30T15:00:00Z".parse().unwrap();
    let to = "2026-05-31T15:00:00Z".parse().unwrap();
    for (query, merchant, scope, expected) in [
        (Some("北店"), None, None, &[id(16), id(17), id(19)][..]),
        (
            Some("スーパー北口"),
            None,
            None,
            &[id(16), id(17), id(18), id(19)][..],
        ),
        (
            None,
            Some("スーパー北口"),
            Some(PurchaseSpendingScope::Confirmed),
            &[id(16), id(17)][..],
        ),
        (
            None,
            Some("スーパー北口"),
            Some(PurchaseSpendingScope::IncludingPending),
            &[id(16), id(17), id(19)][..],
        ),
        (
            None,
            Some(""),
            Some(PurchaseSpendingScope::Confirmed),
            &[id(21)][..],
        ),
    ] {
        let page = purchases
            .query(
                member,
                PurchaseSearchFilter {
                    household_id: household,
                    own_confirmed_manual: false,
                    from: Some(from),
                    to: Some(to),
                    origin: None,
                    status: None,
                    review_status: None,
                    spending_scope: scope,
                    has_evidence: None,
                    search: query.map(str::to_owned),
                    reporting_merchant: merchant.map(str::to_owned),
                    category_id: None,
                    uncategorized: false,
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
        let mut ids = page.rows.into_iter().map(|row| row.id).collect::<Vec<_>>();
        ids.sort_unstable();
        assert_eq!(ids, expected);
    }
    merchant_aliases::remove(&pool, household, owner, "Ｍ北店", "スーパー北口")
        .await
        .unwrap();
    let rows = merchant_aliases::spending(&pool, household, member, "2026-05", false)
        .await
        .unwrap();
    assert_eq!(rows.len(), 4);
}
