use catalog_application::category::{
    CategoryMutation, CategoryMutationError, CategoryParentQuery, CreateCategoryCommand,
    UpdateCategoryNameCommand, UpdateCategoryParentCommand,
};
use catalog_domain::category::{ActorId, CategoryId, HouseholdId};
use catalog_postgres::category_mutation::PostgresCategoryMutation;
use diesel::{ExpressionMethods, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{categories, household_members, households, members};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn moving_categories_preserves_the_tree_and_rejects_invalid_or_stale_parents() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let actor = Uuid::now_v7();
    let home = Uuid::now_v7();
    let other = Uuid::now_v7();
    let food = Uuid::now_v7();
    let dessert = Uuid::now_v7();
    let chocolate = Uuid::now_v7();
    let root_chocolate = Uuid::now_v7();
    let legacy_one = Uuid::now_v7();
    let legacy_two = Uuid::now_v7();
    let archived = Uuid::now_v7();
    let archived_child = Uuid::now_v7();
    let elsewhere = Uuid::now_v7();
    let mut conn = pool.get().await.unwrap();
    insert_into(members::table)
        .values((
            members::id.eq(actor),
            members::oidc_subject.eq("category-parent-actor"),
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
        .values([
            (
                household_members::household_id.eq(home),
                household_members::member_id.eq(actor),
                household_members::role.eq("MEMBER"),
            ),
            (
                household_members::household_id.eq(other),
                household_members::member_id.eq(actor),
                household_members::role.eq("MEMBER"),
            ),
        ])
        .execute(&mut conn)
        .await
        .unwrap();
    for (id, household, name, parent, hidden) in [
        (food, home, "Food", None, false),
        (dessert, home, "Dessert", None, false),
        (chocolate, home, "Chocolate", Some(dessert), false),
        (root_chocolate, home, "Chocolate", None, false),
        (legacy_one, home, "Legacy", None, false),
        (legacy_two, home, "Legacy", None, false),
        (archived, home, "Archived", None, true),
        (
            archived_child,
            home,
            "Archived child",
            Some(archived),
            false,
        ),
        (elsewhere, other, "Food in another household", None, false),
    ] {
        insert_into(categories::table)
            .values((
                categories::id.eq(id),
                categories::household_id.eq(household),
                categories::name.eq(name),
                categories::parent_id.eq(parent),
                categories::archived.eq(hidden),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    drop(conn);

    let store = PostgresCategoryMutation::new(pool.clone());
    let query = |household: Uuid, category: Uuid| CategoryParentQuery {
        actor_id: ActorId::from(actor),
        household_id: HouseholdId::from(household),
        category_id: CategoryId::from(category),
    };
    let change = |category: Uuid, parent: Option<Uuid>, version| UpdateCategoryParentCommand {
        category: query(home, category),
        parent_id: parent.map(CategoryId::from),
        expected_revision: version,
    };
    let initial = store.parent(query(home, dessert)).await.unwrap();
    assert!(initial.parent_id.is_none());
    assert!(matches!(
        store.parent(query(other, dessert)).await,
        Err(CategoryMutationError::NotFound)
    ));
    assert!(matches!(
        store
            .update_parent(change(dessert, Some(elsewhere), initial.revision))
            .await,
        Err(CategoryMutationError::NotFound)
    ));
    assert!(matches!(
        store
            .update_parent(change(dessert, Some(archived_child), initial.revision))
            .await,
        Err(CategoryMutationError::ArchivedParent)
    ));
    assert!(matches!(
        store
            .create(CreateCategoryCommand {
                actor_id: ActorId::from(actor),
                household_id: HouseholdId::from(home),
                category_id: CategoryId::from(Uuid::now_v7()),
                parent_id: Some(CategoryId::from(archived_child)),
                name: "Cannot create under an archived category".into(),
            })
            .await,
        Err(CategoryMutationError::ArchivedParent)
    ));
    for parent in [dessert, chocolate] {
        assert!(matches!(
            store
                .update_parent(change(dessert, Some(parent), initial.revision))
                .await,
            Err(CategoryMutationError::ParentCycle)
        ));
    }
    assert!(matches!(
        store
            .create(CreateCategoryCommand {
                actor_id: ActorId::from(actor),
                household_id: HouseholdId::from(home),
                category_id: CategoryId::from(Uuid::now_v7()),
                parent_id: None,
                name: "Food".to_owned(),
            })
            .await,
        Err(CategoryMutationError::DuplicateSibling)
    ));
    assert!(matches!(
        store
            .update_name(UpdateCategoryNameCommand {
                actor_id: ActorId::from(actor),
                category_id: CategoryId::from(dessert),
                name: "Food".to_owned(),
            })
            .await,
        Err(CategoryMutationError::DuplicateSibling)
    ));
    let child_version = store.parent(query(home, chocolate)).await.unwrap().revision;
    assert!(matches!(
        store
            .update_parent(change(chocolate, None, child_version))
            .await,
        Err(CategoryMutationError::DuplicateSibling)
    ));
    for old in [legacy_one, legacy_two] {
        let snapshot = store.parent(query(home, old)).await.unwrap();
        let unchanged = store
            .update_parent(change(old, None, snapshot.revision))
            .await
            .unwrap();
        assert_eq!(unchanged.revision, snapshot.revision);
    }
    let colored = catalog_postgres::category_color::set(&pool, home, actor, legacy_one, Some(3))
        .await
        .unwrap();
    assert_eq!(colored.chart_color, Some(3));
    let updated = store
        .update_parent(change(dessert, Some(food), initial.revision))
        .await
        .unwrap();
    assert_eq!(updated.category_id, CategoryId::from(dessert));
    assert_eq!(updated.parent_id, Some(CategoryId::from(food)));
    let child = store.parent(query(home, chocolate)).await.unwrap();
    assert_eq!(child.parent_id, Some(CategoryId::from(dessert)));
    assert!(matches!(
        store
            .update_parent(change(dessert, None, initial.revision))
            .await,
        Err(CategoryMutationError::RevisionConflict)
    ));
    let reverted = store
        .update_parent(change(dessert, None, updated.revision))
        .await
        .unwrap();
    assert!(reverted.parent_id.is_none());

    let food_rev = store.parent(query(home, food)).await.unwrap().revision;
    let (left, right) = tokio::join!(
        store.update_parent(change(food, Some(dessert), food_rev)),
        store.update_parent(change(dessert, Some(food), reverted.revision)),
    );
    assert!(matches!(
        (left, right),
        (Ok(_), Err(CategoryMutationError::ParentCycle))
            | (Err(CategoryMutationError::ParentCycle), Ok(_))
    ));
}
