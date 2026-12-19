use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{household_members, households, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use household_application::{
    create_household::CreateHouseholdCommand,
    membership::{DeleteHouseholdCommand, HouseholdMembershipHandler, MembershipHandlerError},
};
use household_postgres::{
    create_household::persist_create_household, household_membership::PostgresHouseholdMembership,
};
use uuid::Uuid;

#[tokio::test]
async fn only_the_owner_can_delete_a_household_and_its_rows_cascade() {
    let db = TestPostgres::start().await.unwrap();
    apply_migrations(db.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(db.connection_url())
        .await
        .unwrap();
    let owner = Uuid::now_v7();
    let member = Uuid::now_v7();
    let mut conn = pool.get().await.unwrap();
    for (id, label) in [(owner, "owner"), (member, "member")] {
        insert_into(members::table)
            .values((
                members::id.eq(id),
                members::oidc_subject.eq(label),
                members::display_name.eq(label),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let created = persist_create_household(
        &pool,
        CreateHouseholdCommand {
            actor_id: owner.into(),
            name: "削除対象".into(),
            member_names: Vec::new(),
        },
    )
    .await
    .unwrap();
    let id = Uuid::parse_str(&created.household_id).unwrap();
    insert_into(household_members::table)
        .values((
            household_members::household_id.eq(id),
            household_members::member_id.eq(member),
            household_members::role.eq("MEMBER"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();

    let store = PostgresHouseholdMembership::new(pool.clone());
    let request = |actor_id: Uuid| DeleteHouseholdCommand {
        actor_id: actor_id.to_string(),
        household_id: id.to_string(),
    };
    assert!(matches!(
        store.delete_household(request(member)).await,
        Err(MembershipHandlerError::NotFound)
    ));
    assert!(
        households::table
            .find(id)
            .select(households::id)
            .first::<Uuid>(&mut conn)
            .await
            .is_ok()
    );

    let deleted = store.delete_household(request(owner)).await.unwrap();
    assert_eq!(deleted, id.to_string());
    assert!(
        households::table
            .find(id)
            .select(households::id)
            .first::<Uuid>(&mut conn)
            .await
            .is_err()
    );
    assert!(
        household_members::table
            .filter(household_members::household_id.eq(id))
            .count()
            .get_result::<i64>(&mut conn)
            .await
            .unwrap()
            == 0
    );
}
