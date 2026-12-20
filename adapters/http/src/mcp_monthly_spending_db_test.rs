use std::sync::Arc;

use bookkeeping_application::monthly_spending_query::MonthlySpendingQuery;
use bookkeeping_postgres::monthly_spending_query::PostgresMonthlySpendingQuery;
use diesel_async::SimpleAsyncConnection;
use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};

use super::*;

#[tokio::test]
async fn chart_read_matches_web_and_distinguishes_missing_pending_items() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(include_str!("purchase_audit_fixture.sql"))
        .await
        .unwrap();
    conn.batch_execute(
        "INSERT INTO purchases (id, household_id, occurred_at, merchant, status, revision,
            allocation_rule_version, created_by, date_precision, review_status, created_by_kind)
         SELECT '00000000-0000-0000-0000-000000000015', household_id, '2026-02-01 02:00Z',
            merchant, 'DRAFT', 1, 0, created_by, 'DATE_TIME', 'pending', 'agent'
         FROM purchases WHERE id = '00000000-0000-0000-0000-000000000011'",
    )
    .await
    .unwrap();
    drop(conn);

    let port: Arc<dyn MonthlySpendingQuery> =
        Arc::new(PostgresMonthlySpendingQuery::new(pool.clone()));
    let schema = async_graphql::Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(port)
        .finish();
    let household_id = Uuid::from_u128(1);
    let households = [HouseholdContext {
        household_id,
        actor_id: Uuid::from_u128(3),
        name: "Example".into(),
    }];
    let read = async |include_pending| {
        execute(
            &schema,
            &pool,
            &households,
            ReadParameters::MonthlySpending,
            json!({
                "household_id": household_id,
                "from_month": "2026-01",
                "to_month": "2026-02",
                "include_pending": include_pending,
            })
            .as_object()
            .cloned(),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap()
    };
    let confirmed = read(false).await;
    let inclusive = read(true).await;

    let web = schema
        .execute(
            Request::new(
                "query($h: ID!) {
                  monthlyCategorySpending(householdId: $h, from: \"2026-01\", to: \"2026-02\", includePending: true) {
                    period categoryId categoryName amountYen expenseYen refundYen
                  }
                  monthlySpendingCoverage(householdId: $h, from: \"2026-01\", to: \"2026-02\") {
                    period pendingWithoutItemsCount
                  }
                }",
            )
            .variables(Variables::from_json(json!({
                "h": encode_household_id(household_id).as_str(),
            })))
            .data(Actor(households[0].actor_id)),
        )
        .await;
    assert!(web.errors.is_empty(), "{:?}", web.errors);
    let web = web.data.into_json().unwrap();
    let chart = web["monthlyCategorySpending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            json!({
                "month": row["period"],
                "category_id": row["categoryId"],
                "category_name": row["categoryName"],
                "amount_yen": row["amountYen"],
                "expense_yen": row["expenseYen"],
                "refund_yen": row["refundYen"],
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(inclusive["category_spending"], json!(chart));
    assert_eq!(
        inclusive["pending_coverage"][0],
        json!({
            "month": web["monthlySpendingCoverage"][0]["period"],
            "pending_without_items_count": 1,
        })
    );
    assert_eq!(
        web["monthlySpendingCoverage"][0]["pendingWithoutItemsCount"],
        1
    );
    assert!(confirmed.get("pending_coverage").is_none());
    let grocery = confirmed["category_spending"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["category_name"] == "Groceries")
        .unwrap();
    assert_eq!(grocery["month"], "2026-01");
    assert_eq!(grocery["amount_yen"], 880);
    assert_eq!(grocery["expense_yen"], 1000);
    assert_eq!(grocery["refund_yen"], 120);
    assert!(
        inclusive["category_spending"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["month"] == "2026-02" && row["expense_yen"] == 120)
    );
    assert!(
        confirmed["category_spending"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["expense_yen"] != 120)
    );

    let outsider = [HouseholdContext {
        household_id,
        actor_id: Uuid::from_u128(4),
        name: "Not authorized".into(),
    }];
    assert!(
        execute(
            &schema,
            &pool,
            &outsider,
            ReadParameters::MonthlySpending,
            json!({
                "household_id": household_id,
                "from_month": "2026-01",
                "to_month": "2026-02",
            })
            .as_object()
            .cloned(),
        )
        .await
        .is_err()
    );
    postgres.terminate().await.unwrap();
}
