use diesel::{
    QueryableByName, sql_query,
    sql_types::{BigInt, Text},
};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use evidence_postgres::{document_memos::Error, purchase_memos};
use uuid::Uuid;

#[derive(QueryableByName)]
struct Snapshot {
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    review_status: String,
    #[diesel(sql_type = BigInt)]
    amount_yen: i64,
    #[diesel(sql_type = BigInt)]
    memo_versions: i64,
    #[diesel(sql_type = BigInt)]
    documents: i64,
}

#[tokio::test]
async fn confirmed_purchase_memo_does_not_change_accounting_or_accept_stale_writes() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name)
         VALUES ('00000000-0000-0000-0000-000000000001', 'Fixture');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
             ('00000000-0000-0000-0000-000000000010','memo-writer','Writer'),
             ('00000000-0000-0000-0000-000000000011','outside-user','Outside');
         INSERT INTO household_members (household_id, member_id, role)
         VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000010','OWNER');
         INSERT INTO purchases
             (id, household_id, occurred_at, merchant, status, allocation_rule_version, created_by, review_status)
         VALUES ('00000000-0000-0000-0000-000000000030','00000000-0000-0000-0000-000000000001',
                 '2026-12-01T00:00:00Z','Fixture store','POSTED',0,
                 '00000000-0000-0000-0000-000000000010','confirmed');
         INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen)
         VALUES ('00000000-0000-0000-0000-000000000031','00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000030','Fixture line',400);",
    ).await.unwrap();
    let purchase = Uuid::from_u128(0x30);
    let member = Uuid::from_u128(0x10);
    let outside = Uuid::from_u128(0x11);
    let initial = purchase_memos::read(&pool, purchase, member).await.unwrap();
    assert_eq!(initial.revision, 0);
    assert!(initial.text.is_empty());
    assert!(matches!(
        purchase_memos::read(&pool, purchase, outside).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        purchase_memos::update(&pool, purchase, outside, 0, "失敗".into()).await,
        Err(Error::NotFound)
    ));

    let (first, second) = tokio::join!(
        purchase_memos::update(&pool, purchase, member, 0, "1行目\n2行目".into()),
        purchase_memos::update(&pool, purchase, member, 0, "並行編集".into()),
    );
    let saved = match (first, second) {
        (Ok(saved), Err(Error::Conflict)) | (Err(Error::Conflict), Ok(saved)) => saved,
        other => panic!("unexpected concurrent result: {other:?}"),
    };
    assert_eq!(saved.revision, 1);
    assert_eq!(
        purchase_memos::read(&pool, purchase, member).await.unwrap(),
        saved
    );
    let cleared = purchase_memos::update(&pool, purchase, member, 1, String::new())
        .await
        .unwrap();
    assert_eq!(cleared.revision, 2);
    assert!(cleared.text.is_empty());

    let snapshot = sql_query(
        "SELECT p.revision, p.review_status, i.amount_yen,
                (SELECT count(*) FROM purchase_memo_revisions) AS memo_versions,
                (SELECT count(*) FROM source_documents) AS documents
         FROM purchases p JOIN purchase_items i ON i.purchase_id = p.id",
    )
    .get_result::<Snapshot>(&mut conn)
    .await
    .unwrap();
    assert_eq!(
        (
            snapshot.revision,
            snapshot.review_status.as_str(),
            snapshot.amount_yen
        ),
        (1, "confirmed", 400)
    );
    assert_eq!((snapshot.memo_versions, snapshot.documents), (2, 0));

    drop(conn);
    postgres.terminate().await.unwrap();
}
