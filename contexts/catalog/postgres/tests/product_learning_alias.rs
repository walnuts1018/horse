use catalog_application::product_learning::{
    ProductLearningCommand, ProductLearningKind, decide_product_learning,
};
use catalog_postgres::product_learning::persist_product_learning_in_transaction;
use diesel::{ExpressionMethods, QueryDsl, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{
    household_members, households, members, product_aliases, product_concepts, product_variants,
    purchase_items, purchases,
};
use horse_test_infra::{TestPostgres, apply_migrations};
use uuid::Uuid;

#[tokio::test]
async fn re_learning_keeps_the_trimmed_alias_text() {
    let postgres = TestPostgres::start().await.unwrap();
    apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();

    let household_id = Uuid::now_v7();
    let member_id = Uuid::now_v7();
    let concept_id = Uuid::now_v7();
    let variant_id = Uuid::now_v7();
    let purchase_id = Uuid::now_v7();
    let item_id = Uuid::now_v7();
    let occurred_at = chrono::Utc::now();

    insert_into(households::table)
        .values((
            households::id.eq(household_id),
            households::name.eq("Product learning"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(members::table)
        .values((
            members::id.eq(member_id),
            members::oidc_subject.eq(format!("product-learning-{member_id}")),
            members::display_name.eq("Product learning"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(household_members::table)
        .values((
            household_members::household_id.eq(household_id),
            household_members::member_id.eq(member_id),
            household_members::role.eq("OWNER"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(product_concepts::table)
        .values((
            product_concepts::id.eq(concept_id),
            product_concepts::household_id.eq(household_id),
            product_concepts::name.eq("Aliased product"),
            product_concepts::normalized_name.eq("aliased product"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(product_variants::table)
        .values((
            product_variants::id.eq(variant_id),
            product_variants::household_id.eq(household_id),
            product_variants::concept_id.eq(concept_id),
            product_variants::name.eq("Aliased product"),
            product_variants::normalized_name.eq("aliased product"),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(purchases::table)
        .values((
            purchases::id.eq(purchase_id),
            purchases::household_id.eq(household_id),
            purchases::occurred_at.eq(occurred_at),
            purchases::merchant.eq("Store"),
            purchases::status.eq("DRAFT"),
            purchases::revision.eq(1_i64),
            purchases::allocation_rule_version.eq(1_i64),
            purchases::created_by.eq(member_id),
        ))
        .execute(&mut conn)
        .await
        .unwrap();
    insert_into(purchase_items::table)
        .values((
            purchase_items::id.eq(item_id),
            purchase_items::household_id.eq(household_id),
            purchase_items::purchase_id.eq(purchase_id),
            purchase_items::name.eq("Aliased product"),
            purchase_items::amount_yen.eq(500_i64),
            purchase_items::revision.eq(1_i64),
            purchase_items::allocation_override.eq(false),
            purchase_items::field_revisions.eq(serde_json::json!({})),
        ))
        .execute(&mut conn)
        .await
        .unwrap();

    let decision = || {
        decide_product_learning(ProductLearningCommand {
            household_id: household_id.into(),
            actor_id: member_id.into(),
            purchase_id: purchase_id.into(),
            item_id: item_id.into(),
            raw_name: "  Aliased  Product  ".to_owned(),
            previous_variant_id: None,
            variant_id: Some(variant_id.into()),
            variant_changed: true,
            merchant: "Store".to_owned(),
            learning: Some(ProductLearningKind::MerchantAlias),
        })
        .unwrap()
        .unwrap()
    };
    persist_product_learning_in_transaction(&mut conn, decision())
        .await
        .unwrap();
    persist_product_learning_in_transaction(&mut conn, decision())
        .await
        .unwrap();

    let saved = product_aliases::table
        .filter(product_aliases::household_id.eq(household_id))
        .select((product_aliases::alias_text, product_aliases::revision))
        .first::<(String, i64)>(&mut conn)
        .await
        .unwrap();
    assert_eq!(saved, ("Aliased  Product".to_owned(), 2));
}
