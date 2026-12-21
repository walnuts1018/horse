use catalog_application::category::{
    CategoryMutation, CategoryMutationError, CreateCategoryCommand, SetCategoryArchivedCommand,
    UpdateCategoryNameCommand,
};
use catalog_domain::category::{ActorId, CategoryId, HouseholdId};
use catalog_postgres::category_mutation::PostgresCategoryMutation;
use diesel::{ExpressionMethods, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{household_members, households, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn category_names_are_unique_within_each_household_including_archived_categories() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let actor = Uuid::now_v7();
    let first_household = Uuid::now_v7();
    let second_household = Uuid::now_v7();
    let mut conn = pool.get().await.unwrap();
    insert_into(members::table)
        .values((
            members::id.eq(actor),
            members::oidc_subject.eq("category-names-actor"),
            members::display_name.eq("Actor"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    for household in [first_household, second_household] {
        insert_into(households::table)
            .values((households::id.eq(household), households::name.eq("Home")))
            .execute(&mut conn)
            .await
            .unwrap();
        insert_into(household_members::table)
            .values((
                household_members::household_id.eq(household),
                household_members::member_id.eq(actor),
                household_members::role.eq("MEMBER"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    drop(conn);

    let store = PostgresCategoryMutation::new(pool);
    let create = |household, name: &str| CreateCategoryCommand {
        actor_id: ActorId::from(actor),
        household_id: HouseholdId::from(household),
        category_id: CategoryId::from(Uuid::now_v7()),
        name: name.into(),
    };
    let (first, second) = tokio::join!(
        store.create(create(first_household, "食品")),
        store.create(create(first_household, " 食品 ")),
    );
    let saved = match (first, second) {
        (Ok(saved), Err(CategoryMutationError::DuplicateName))
        | (Err(CategoryMutationError::DuplicateName), Ok(saved)) => saved,
        unexpected => panic!("Expected exactly one category creation: {unexpected:?}"),
    };
    assert_eq!(saved.name.as_str(), "食品");
    store
        .set_archived(SetCategoryArchivedCommand {
            actor_id: ActorId::from(actor),
            category_id: saved.id,
            archived: true,
        })
        .await
        .unwrap();
    let renamed = store
        .create(create(first_household, "日用品"))
        .await
        .unwrap();
    assert!(matches!(
        store
            .update_name(UpdateCategoryNameCommand {
                actor_id: ActorId::from(actor),
                category_id: renamed.id,
                name: "食品".into(),
            })
            .await,
        Err(CategoryMutationError::DuplicateName)
    ));
    assert!(store.create(create(second_household, "食品")).await.is_ok());
}
