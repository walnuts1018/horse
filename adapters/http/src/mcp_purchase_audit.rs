use chrono::{Datelike, NaiveDate};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{Bool, Date, Jsonb, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::PgPool;
use rmcp::ErrorData;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::{HouseholdContext, read_contract::input_error};

pub(super) const NAME: &str = "get_purchase_audit_summary";
pub(super) const DESCRIPTION: &str = "Reconcile purchases against a spreadsheet without paging through individual records. Returns JPY amounts, purchase and item counts, monthly, category, member burden, review-state, and recorded payer breakdowns. Dates are inclusive in Asia/Tokyo (up to 731 days). Defaults to confirmed purchases; include_pending also counts pending purchases, not rejected or deleted. Amounts include posted corrections; item counts exclude correction rows. Legacy payers are reported separately from explicitly unknown payers. This does not report transfers or settlement.";
const MAX_DAYS: i64 = 731;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    pub(super) household_id: Uuid,
    from: String,
    through: String,
    #[serde(default)]
    include_pending: bool,
}

#[derive(QueryableByName)]
struct AuditRow {
    #[diesel(sql_type = Jsonb)]
    payload: Value,
}

fn date(field: &str, value: &str) -> Result<NaiveDate, ErrorData> {
    let parsed = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok();
    parsed
        .filter(|date| (1..=9999).contains(&date.year()) && date.to_string() == value)
        .ok_or_else(|| {
            input_error(
                field,
                "invalid_type_or_format",
                "Use an existing date in YYYY-MM-DD format.",
            )
        })
}

fn read_error(error: impl std::fmt::Display) -> ErrorData {
    tracing::error!(%error, "purchase audit aggregation failed");
    ErrorData::internal_error("Unable to calculate purchase audit totals.", None)
}

fn unavailable() -> ErrorData {
    ErrorData::invalid_params(
        "Household is not available to this user.",
        Some(json!({"code": "HOUSEHOLD_UNAVAILABLE"})),
    )
}

pub(super) async fn execute(
    pool: &PgPool,
    household: &HouseholdContext,
    input: Input,
) -> Result<Value, ErrorData> {
    let from = date("from", &input.from)?;
    let through = date("through", &input.through)?;
    if from > through {
        return Err(input_error(
            "through",
            "out_of_order",
            "Use a date on or after from.",
        ));
    }
    if (through - from).num_days() >= MAX_DAYS {
        return Err(input_error(
            "through",
            "out_of_range",
            "Use a date range of at most 731 inclusive days.",
        ));
    }
    let mut conn = pool.get().await.map_err(read_error)?;
    let mut report = sql_query(include_str!("mcp_purchase_audit.sql"))
        .bind::<SqlUuid, _>(household.household_id)
        .bind::<SqlUuid, _>(household.actor_id)
        .bind::<Date, _>(from)
        .bind::<Date, _>(through)
        .bind::<Bool, _>(input.include_pending)
        .get_result::<AuditRow>(&mut conn)
        .await
        .optional()
        .map_err(read_error)?
        .ok_or_else(unavailable)?
        .payload;

    for (key, maximum, kind) in [
        ("by_category", 512, NodeKind::Category),
        ("burden_by_member", 128, NodeKind::Member),
    ] {
        let rows = report[key]
            .as_array_mut()
            .ok_or_else(|| read_error("invalid rows"))?;
        if rows.len() > maximum {
            return Err(input_error(
                "through",
                "too_many_groups",
                "Use a shorter date range to limit the number of groups.",
            ));
        }
        let id_key = if key == "by_category" {
            "category_id"
        } else {
            "member_id"
        };
        for row in rows {
            if let Some(id) = row[id_key].as_str() {
                let uuid = Uuid::parse_str(id).map_err(read_error)?;
                row[id_key] = json!(encode(kind, uuid));
            }
        }
    }
    report["household_id"] = json!(household.household_id);
    report["from"] = json!(input.from);
    report["through"] = json!(input.through);
    report["include_pending"] = json!(input.include_pending);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use diesel_async::SimpleAsyncConnection;

    use super::*;

    #[tokio::test]
    async fn audit_is_scoped_and_uses_tokyo_dates_and_recorded_spending() {
        let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(postgres.connection_url())
            .await
            .unwrap();
        {
            let mut conn = pool.get().await.unwrap();
            conn.batch_execute(include_str!("mcp_purchase_audit_fixture.sql"))
                .await
                .unwrap();
        }
        let mut household = HouseholdContext {
            household_id: Uuid::from_u128(1),
            name: "Example".into(),
            actor_id: Uuid::from_u128(3),
        };
        let input = |include_pending| Input {
            household_id: household.household_id,
            from: "2026-01-01".into(),
            through: "2026-02-01".into(),
            include_pending,
        };
        let result = execute(&pool, &household, input(false)).await.unwrap();
        assert_eq!(
            result["totals"],
            json!({"amount_yen": 880, "purchase_count": 1, "item_count": 2, "adjustment_yen": -20})
        );
        assert_eq!(
            result["negative_items"],
            json!({"amount_yen": -100, "item_count": 1})
        );
        assert_eq!(result["by_month"][0]["month"], "2026-01");
        assert_eq!(result["by_category"][0]["category_name"], "Groceries");
        assert_eq!(result["by_category"][0]["amount_yen"], 880);
        assert_eq!(result["burden_by_member"][0]["amount_yen"], 880);
        let result = execute(&pool, &household, input(true)).await.unwrap();
        assert_eq!(
            result["totals"],
            json!({"amount_yen": 1000, "purchase_count": 2, "item_count": 3, "adjustment_yen": -20})
        );
        assert_eq!(result["by_month"][1]["month"], "2026-02");
        assert_eq!(result["by_recorded_payer_kind"][1]["payer_kind"], "unknown");
        assert_eq!(result["by_recorded_payer_kind"][1]["amount_yen"], 120);
        assert_eq!(result["by_review_status"][1]["review_status"], "pending");
        assert_eq!(result["by_category"][1]["category_id"], Value::Null);

        let unauthorized = input(true);
        household.actor_id = Uuid::from_u128(4);
        assert!(execute(&pool, &household, unauthorized).await.is_err());
        postgres.terminate().await.unwrap();
    }
}
