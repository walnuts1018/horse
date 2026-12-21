use catalog_postgres::{category::CategoryWorkflowError, category_color};
use diesel::{ExpressionMethods, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{categories, household_members, households, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn custom_color_is_scoped_to_the_household_and_can_be_cleared() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let actor = Uuid::now_v7();
    let home = Uuid::now_v7();
    let other = Uuid::now_v7();
    let category = Uuid::now_v7();
    let mut conn = pool.get().await.unwrap();
    insert_into(members::table)
        .values((
            members::id.eq(actor),
            members::oidc_subject.eq("category-colors-actor"),
            members::display_name.eq("Actor"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(households::table)
        .values([
            (households::id.eq(home), households::name.eq("Home")),
            (households::id.eq(other), households::name.eq("Other")),
        ])
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(household_members::table)
        .values((
            household_members::household_id.eq(home),
            household_members::member_id.eq(actor),
            household_members::role.eq("MEMBER"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(categories::table)
        .values((
            categories::id.eq(category),
            categories::household_id.eq(home),
            categories::name.eq("Food"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    drop(conn);

    assert!(
        category_color::list(&pool, home, actor)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        category_color::set(&pool, other, actor, category, Some(17)).await,
        Err(CategoryWorkflowError::NotAMember)
    ));
    assert!(
        category_color::set(&pool, home, actor, category, Some(18))
            .await
            .is_err()
    );
    category_color::set(&pool, home, actor, category, Some(17))
        .await
        .unwrap();
    let colors = category_color::list(&pool, home, actor).await.unwrap();
    assert_eq!(colors.len(), 1);
    assert_eq!((colors[0].id, colors[0].chart_color), (category, Some(17)));
    category_color::set(&pool, home, actor, category, None)
        .await
        .unwrap();
    assert!(
        category_color::list(&pool, home, actor)
            .await
            .unwrap()
            .is_empty()
    );
}
