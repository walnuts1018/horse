use catalog_application::category::CategoryMutation;
use catalog_postgres::category_mutation::PostgresCategoryMutation;
use diesel::dsl::exists;
use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationError, MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};

use super::*;

#[tokio::test]
async fn deleting_categories_preserves_references_and_respects_household_access() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    {
        let mut conn = pool.get().await.unwrap();
        conn.batch_execute(
            r#"
            INSERT INTO households (id, name) VALUES
                ('00000000-0000-0000-0000-000000000001', 'Home'),
                ('00000000-0000-0000-0000-000000000002', 'Other');
            INSERT INTO members (id, oidc_subject, display_name) VALUES
                ('00000000-0000-0000-0000-000000000003', 'category-member', 'Member');
            INSERT INTO household_members (household_id, member_id, role) VALUES
                ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER');
            INSERT INTO categories (id, household_id, name) VALUES
                ('00000000-0000-0000-0000-000000000010', '00000000-0000-0000-0000-000000000001', 'Unused'),
                ('00000000-0000-0000-0000-000000000011', '00000000-0000-0000-0000-000000000001', 'Purchase item'),
                ('00000000-0000-0000-0000-000000000012', '00000000-0000-0000-0000-000000000001', 'Draft'),
                ('00000000-0000-0000-0000-000000000013', '00000000-0000-0000-0000-000000000001', 'Proposed'),
                ('00000000-0000-0000-0000-000000000014', '00000000-0000-0000-0000-000000000002', 'Elsewhere');
            INSERT INTO purchases (id, household_id, occurred_at, merchant, status, review_status, created_by,
                                   allocation_rule_version, confirmed_by_member_id, confirmed_at) VALUES
                ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000001', now(),
                 'Shop', 'POSTED', 'confirmed', '00000000-0000-0000-0000-000000000003',
                 0, '00000000-0000-0000-0000-000000000003', now());
            INSERT INTO purchase_items (id, household_id, purchase_id, name, category_id, amount_yen) VALUES
                ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000001',
                 '00000000-0000-0000-0000-000000000020', 'Item', '00000000-0000-0000-0000-000000000011', 500);
            INSERT INTO shared_purchase_drafts (id, household_id, payload) VALUES
                ('00000000-0000-0000-0000-000000000022', '00000000-0000-0000-0000-000000000001',
                 '{"items":[{"categoryId":"00000000-0000-0000-0000-000000000012"}]}');
            "#,
        )
        .await
        .unwrap();
        let proposed_category = encode(NodeKind::Category, test_id(13)).to_string();
        diesel::sql_query(
            "INSERT INTO mcp_purchase_correction_proposals
                (id, household_id, purchase_id, proposed_by, base_revision, idempotency_key, reason, previous, proposed)
             VALUES ($1, $2, $3, $4, 1, 'keep-category', 'Correction', '{}', $5)",
        )
        .bind::<diesel::sql_types::Uuid, _>(test_id(23))
        .bind::<diesel::sql_types::Uuid, _>(test_id(1))
        .bind::<diesel::sql_types::Uuid, _>(test_id(20))
        .bind::<diesel::sql_types::Uuid, _>(test_id(3))
        .bind::<diesel::sql_types::Jsonb, _>(json!({"itemMetadataPatch":{"items":[{"categoryId":proposed_category}]}}))
        .execute(&mut conn)
        .await
        .unwrap();
    }

    let schema = Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .register_output_type::<MutationError>()
        .data(Arc::new(PostgresCategoryMutation::new(pool.clone())) as Arc<dyn CategoryMutation>)
        .finish();
    let household = HouseholdContext {
        household_id: test_id(1),
        actor_id: test_id(3),
        name: "Home".into(),
    };
    let forbidden = run_graphql(
        &schema,
        &household,
        DELETE_CATEGORY,
        json!({"input":{"categoryId":encode(NodeKind::Category,test_id(14))}}),
        "result",
    )
    .await
    .unwrap();
    assert_eq!(forbidden["code"], "NOT_FOUND");

    let delete_through_mcp = async |category: u128| {
        execute(
            &schema,
            &pool,
            std::slice::from_ref(&household),
            ManagementTool::Categories,
            Some(object(json!({
                "household_id": test_id(1),
                "action": "delete",
                "category_id": test_id(category),
            }))),
        )
        .await
    };
    for referenced in [11, 12, 13] {
        let error = delete_through_mcp(referenced).await.unwrap_err();
        assert_eq!(error.data.unwrap()["code"], "CONFLICT");
        assert!(error.message.contains("非表示"));
    }
    let deleted = delete_through_mcp(10)
        .await
        .unwrap()
        .structured_content
        .unwrap();
    assert_eq!(
        deleted["deleted_category_id"],
        encode(NodeKind::Category, test_id(10)).as_str(),
    );

    let mut conn = pool.get().await.unwrap();
    assert_eq!(
        categories::table
            .select(categories::id)
            .order(categories::id)
            .load::<Uuid>(&mut conn)
            .await
            .unwrap(),
        [test_id(11), test_id(12), test_id(13), test_id(14)],
    );
    use horse_postgres_common::schema::public::household_events as events;
    assert!(
        diesel::select(exists(
            events::table
                .filter(events::event_type.eq("category.deleted"))
                .filter(events::entity_id.eq(test_id(10))),
        ))
        .get_result::<bool>(&mut conn)
        .await
        .unwrap()
    );
}

fn test_id(suffix: u128) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-0000-0000-{suffix:012}")).unwrap()
}
