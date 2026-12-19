use super::*;
use diesel::{ExpressionMethods, QueryDsl};
use diesel_async::{RunQueryDsl, SimpleAsyncConnection};
use horse_postgres_common::schema::public::purchases;

#[tokio::test]
async fn timestamp_batches_do_not_change_settlement_or_accept_a_new_calendar_date() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let household_id = Uuid::from_u128(1);
    let member_id = Uuid::from_u128(2);
    let purchase_id = Uuid::from_u128(4);
    let second_id = Uuid::from_u128(5);
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES
           ('00000000-0000-0000-0000-000000000001', 'Household'),
           ('00000000-0000-0000-0000-000000000009', 'Other');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
           ('00000000-0000-0000-0000-000000000002', 'owner-subject', 'Owner'),
           ('00000000-0000-0000-0000-000000000003', 'member-subject', 'Member');
         INSERT INTO household_members (household_id, member_id, role) VALUES
           ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER'),
           ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000003','MEMBER'),
           ('00000000-0000-0000-0000-000000000009','00000000-0000-0000-0000-000000000002','OWNER');
         INSERT INTO purchases (id,household_id,occurred_at,merchant,status,revision,allocation_rule_version,created_by,date_precision,
                                review_status,created_by_kind,confirmed_by_member_id,confirmed_at)
         SELECT p::uuid,'00000000-0000-0000-0000-000000000001','2026-01-01T00:00:00Z','Market','POSTED',1,0,
                '00000000-0000-0000-0000-000000000002','DATE_ONLY','confirmed','agent',
                '00000000-0000-0000-0000-000000000002','2026-01-01T01:00:00Z'
         FROM (VALUES ('00000000-0000-0000-0000-000000000004'),('00000000-0000-0000-0000-000000000005')) AS p(p);
         INSERT INTO purchase_items (id,household_id,purchase_id,name,amount_yen)
         SELECT i::uuid, '00000000-0000-0000-0000-000000000001', p::uuid, 'Item', 900
         FROM (VALUES ('00000000-0000-0000-0000-000000000040','00000000-0000-0000-0000-000000000004'),
                      ('00000000-0000-0000-0000-000000000050','00000000-0000-0000-0000-000000000005')) AS i(i,p);
         INSERT INTO purchase_payers (purchase_id,household_id,kind,member_id)
         SELECT id, household_id, 'MEMBER', '00000000-0000-0000-0000-000000000002' FROM purchases;
         INSERT INTO purchase_item_member_allocations (household_id,purchase_id,item_id,member_id,weight,amount_yen)
         SELECT household_id,purchase_id,id,'00000000-0000-0000-0000-000000000003',1,amount_yen
         FROM purchase_items;",
    )
    .await
    .unwrap();
    drop(conn);
    let roster = [HouseholdContext {
        household_id,
        actor_id: member_id,
        name: "Test".into(),
    }];
    let args = json!({"household_id":household_id,"corrections":[
        {"purchase_id":purchase_id,"expected_revision":1,"occurred_at":"2026-01-01T10:30:00+09:00"},
        {"purchase_id":second_id,"expected_revision":1,"occurred_at":"2025-12-31T22:30:00+09:00"}
    ]});
    let as_of = Utc::now();
    let mut conn = pool.get().await.unwrap();
    let before =
        cross_context_postgres::settlement_query::live_outstanding(&mut conn, household_id, as_of)
            .await
            .unwrap();
    assert!(
        run(&pool, &roster, args.as_object().cloned())
            .await
            .is_err()
    );
    let first_revision = purchases::table
        .find(purchase_id)
        .select(purchases::revision)
        .first::<i64>(&mut conn)
        .await
        .unwrap();
    assert_eq!(first_revision, 1);

    let mut args = args;
    args["corrections"][1]["occurred_at"] = json!("2026-01-01T11:00:00+09:00");
    let result = run(&pool, &roster, args.as_object().cloned())
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(result["settlement_changed"], false);
    assert_eq!(result["corrections"][0]["revision"], 2);
    assert_eq!(
        result["corrections"][0]["before_date_precision"],
        "DATE_ONLY"
    );
    assert_eq!(result["corrections"][0]["date_precision"], "DATE_TIME");
    assert_eq!(
        run(&pool, &roster, args.as_object().cloned())
            .await
            .unwrap()
            .structured_content
            .unwrap(),
        result,
    );
    args["corrections"][0]["occurred_at"] = json!("2026-01-01T11:15:00+09:00");
    assert!(
        run(&pool, &roster, args.as_object().cloned())
            .await
            .is_err()
    );
    assert_eq!(
        cross_context_postgres::settlement_query::live_outstanding(&mut conn, household_id, as_of)
            .await
            .unwrap(),
        before,
    );
    drop(conn);
    postgres.terminate().await.unwrap();
}
