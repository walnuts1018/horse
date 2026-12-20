use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{household_members, households, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use household_application::{
    create_household::CreateHouseholdCommand,
    membership::{HouseholdMembershipHandler, MembershipHandlerError, RenameHouseholdCommand},
};
use household_postgres::{
    create_household::persist_create_household, household_membership::PostgresHouseholdMembership,
};
use uuid::Uuid;

#[tokio::test]
async fn rename_keeps_the_household_and_only_changes_its_name_for_the_owner() {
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
            name: "旅行".into(),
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
    let request = |actor_id: Uuid, name: &str| RenameHouseholdCommand {
        actor_id: actor_id.to_string(),
        household_id: id.to_string(),
        name: name.to_owned(),
        expected_revision: None,
    };
    assert!(
        store
            .rename_household(request(member, "共有"))
            .await
            .is_err()
    );
    assert!(matches!(
        store.rename_household(request(owner, "  ")).await,
        Err(MembershipHandlerError::Decision(_))
    ));
    let query = || {
        households::table
            .find(id)
            .select((households::name, households::revision))
    };
    let original = query().first::<(String, i64)>(&mut conn).await.unwrap();
    assert_eq!(original.0, "旅行");
    let renamed = store
        .rename_household(request(owner, " 旅行と出張 "))
        .await
        .unwrap();
    assert_eq!(renamed.household_id, id.to_string());
    assert_eq!(renamed.name, "旅行と出張");
    assert_eq!(renamed.revision, original.1 + 1);
    assert!(matches!(
        store
            .rename_household(RenameHouseholdCommand {
                expected_revision: Some(original.1),
                ..request(owner, "古い変更")
            })
            .await,
        Err(MembershipHandlerError::Conflict)
    ));
    let no_change = store
        .rename_household(RenameHouseholdCommand {
            expected_revision: Some(renamed.revision),
            ..request(owner, "旅行と出張")
        })
        .await
        .unwrap();
    assert_eq!(no_change.revision, renamed.revision);
    assert_eq!(
        query().first::<(String, i64)>(&mut conn).await.unwrap(),
        ("旅行と出張".into(), original.1 + 1)
    );
}
