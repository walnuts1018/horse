use chrono::{FixedOffset, TimeZone, Utc};
use diesel::{ExpressionMethods, insert_into};
use diesel_async::RunQueryDsl;
use horse_postgres_common::schema::public::{categories, members, purchase_items, purchases};
use household_application::create_household::CreateHouseholdCommand;
use policy_application::budget::{BudgetActorId, BudgetCategoryId, BudgetHouseholdId, BudgetId};
use policy_domain::budget;
use policy_postgres::{policy, policy_query};
use uuid::Uuid;

#[tokio::test]
async fn budget_actuals_count_only_confirmed_posted_purchases() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let actor_id = Uuid::now_v7();
    {
        let mut conn = pool.get().await.unwrap();
        insert_into(members::table)
            .values((
                members::id.eq(actor_id),
                members::oidc_subject.eq("budget-actual-actor"),
                members::display_name.eq("Budget actual actor"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let household = household_postgres::create_household::persist_create_household(
        &pool,
        CreateHouseholdCommand {
            actor_id: actor_id.into(),
            name: "Budget actual household".to_owned(),
            member_names: Vec::new(),
        },
    )
    .await
    .unwrap();
    let household_id = Uuid::parse_str(&household.household_id).unwrap();
    let category_id = Uuid::now_v7();
    {
        let mut conn = pool.get().await.unwrap();
        insert_into(categories::table)
            .values((
                categories::id.eq(category_id),
                categories::household_id.eq(household_id),
                categories::name.eq("食費"),
            ))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let budget_id = Uuid::now_v7();
    policy::persist_create_budget(
        &pool,
        budget::decide_create(budget::CreateBudgetCommand {
            actor_id: BudgetActorId::from_persisted(actor_id),
            household_id: BudgetHouseholdId::from_persisted(household_id),
            id: BudgetId::from_persisted(budget_id),
            category_id: Some(BudgetCategoryId::from_persisted(category_id)),
            name: "食費予算".to_owned(),
            amount_yen: 10_000,
            starts_on: chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
            ends_on: None,
        })
        .unwrap(),
    )
    .await
    .unwrap();

    let tokyo = FixedOffset::east_opt(9 * 60 * 60).unwrap();
    let occurred_at = tokyo
        .with_ymd_and_hms(2026, 3, 15, 12, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    {
        let mut conn = pool.get().await.unwrap();
        for (index, (review_status, amount_yen)) in [
            ("confirmed", 1_000_i64),
            ("pending", 2_000),
            ("rejected", 3_000),
        ]
        .into_iter()
        .enumerate()
        {
            let purchase_id = Uuid::now_v7();
            insert_into(purchases::table)
                .values((
                    purchases::id.eq(purchase_id),
                    purchases::household_id.eq(household_id),
                    purchases::occurred_at.eq(occurred_at),
                    purchases::merchant.eq(format!("店 {index}")),
                    purchases::status.eq("POSTED"),
                    purchases::review_status.eq(review_status),
                    purchases::revision.eq(1_i64),
                    purchases::created_by.eq(actor_id),
                    purchases::allocation_rule_version.eq(0_i64),
                ))
                .execute(&mut conn)
                .await
                .unwrap();
            insert_into(purchase_items::table)
                .values((
                    purchase_items::id.eq(Uuid::now_v7()),
                    purchase_items::household_id.eq(household_id),
                    purchase_items::purchase_id.eq(purchase_id),
                    purchase_items::name.eq("品目"),
                    purchase_items::amount_yen.eq(amount_yen),
                    purchase_items::category_id.eq(Some(category_id)),
                    purchase_items::revision.eq(1_i64),
                    purchase_items::allocation_override.eq(false),
                ))
                .execute(&mut conn)
                .await
                .unwrap();
        }
    }

    let march = policy_query::budgets(
        &pool,
        policy_query::BudgetsQuery {
            actor_id,
            household_id,
            period: "2026-03",
            include_archived: false,
            after_id: None,
            before_id: None,
            first: None,
            last: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(march.rows.len(), 1);
    assert_eq!(march.rows[0].actual_yen, 1_000);
    assert_eq!(march.rows[0].remaining_yen, 9_000);

    let range = policy_query::budget_periods(
        &pool,
        policy_query::BudgetPeriodsQuery {
            actor_id,
            household_id,
            from: "2026-03",
            to: "2026-03",
        },
    )
    .await
    .unwrap();
    assert_eq!(range[0].budgets[0].actual_yen, 1_000);
}
