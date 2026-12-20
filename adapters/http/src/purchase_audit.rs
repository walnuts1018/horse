use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{Datelike, NaiveDate};
use diesel::{
    OptionalExtension, QueryableByName, sql_query,
    sql_types::{Bool, Date, Jsonb, Uuid as SqlUuid},
};
use diesel_async::RunQueryDsl;
use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::PgPool;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal, parse_household_id, with_no_store};

pub(crate) const NAME: &str = "get_purchase_audit_summary";
pub(crate) const DESCRIPTION: &str = "Reconcile purchases against a spreadsheet without paging through individual records. Returns JPY amounts, purchase and item counts, monthly, category, member burden, review-state, and recorded payer breakdowns. Dates are inclusive in Asia/Tokyo (up to 731 days). Defaults to confirmed purchases; include_pending also counts pending purchases, not rejected or deleted. Amounts include posted corrections; item counts exclude cancelled items and correction rows. Legacy payers are reported separately from explicitly unknown payers. This does not report transfers or settlement.";
const MAX_DAYS: i64 = 731;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    pub(crate) household_id: Uuid,
    from: String,
    through: String,
    #[serde(default)]
    include_pending: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportQuery {
    from: String,
    through: String,
    #[serde(default)]
    include_pending: bool,
}

#[derive(Debug)]
pub(crate) enum AuditError {
    Invalid {
        field: &'static str,
        code: &'static str,
        message: &'static str,
    },
    HouseholdUnavailable,
    Internal,
}

fn input_error(field: &'static str, code: &'static str, message: &'static str) -> AuditError {
    AuditError::Invalid {
        field,
        code,
        message,
    }
}

#[derive(QueryableByName)]
struct AuditRow {
    #[diesel(sql_type = Jsonb)]
    payload: Value,
}

fn date(field: &'static str, value: &str) -> Result<NaiveDate, AuditError> {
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

fn read_error(error: impl std::fmt::Display) -> AuditError {
    tracing::error!(%error, "purchase audit aggregation failed");
    AuditError::Internal
}

pub(crate) async fn execute(
    pool: &PgPool,
    member_id: Uuid,
    input: Input,
) -> Result<Value, AuditError> {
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
    let mut report = sql_query(include_str!("purchase_audit.sql"))
        .bind::<SqlUuid, _>(input.household_id)
        .bind::<SqlUuid, _>(member_id)
        .bind::<Date, _>(from)
        .bind::<Date, _>(through)
        .bind::<Bool, _>(input.include_pending)
        .get_result::<AuditRow>(&mut conn)
        .await
        .optional()
        .map_err(read_error)?
        .ok_or(AuditError::HouseholdUnavailable)?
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
    report["household_id"] = json!(input.household_id);
    report["from"] = json!(input.from);
    report["through"] = json!(input.through);
    report["include_pending"] = json!(input.include_pending);
    Ok(report)
}

pub(crate) async fn download(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(raw_household_id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Response {
    let Ok(household_id) = parse_household_id(Some(&raw_household_id)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    with_no_store(export_report(&state.pool, actor.member_id, household_id, query).await)
}

async fn export_report(
    pool: &PgPool,
    member_id: Uuid,
    household_id: Uuid,
    query: ExportQuery,
) -> Response {
    let input = Input {
        household_id,
        from: query.from,
        through: query.through,
        include_pending: query.include_pending,
    };
    match execute(pool, member_id, input).await {
        Ok(report) => (
            [(
                header::CONTENT_DISPOSITION,
                "attachment; filename=horse-purchase-audit.json",
            )],
            Json(report),
        )
            .into_response(),
        Err(AuditError::Invalid { code, .. }) => {
            let message = match code {
                "out_of_order" => "終了日は開始日以降にしてください。",
                "out_of_range" => "期間は731日以内で指定してください。",
                "too_many_groups" => "集計の内訳が多すぎます。期間を短くしてください。",
                _ => "開始日と終了日を確認してください。",
            };
            (StatusCode::BAD_REQUEST, Json(json!({"message": message}))).into_response()
        }
        Err(AuditError::HouseholdUnavailable) => StatusCode::NOT_FOUND.into_response(),
        Err(AuditError::Internal) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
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
            conn.batch_execute(include_str!("purchase_audit_fixture.sql"))
                .await
                .unwrap();
        }
        let household_id = Uuid::from_u128(1);
        let member_id = Uuid::from_u128(3);
        let input = |include_pending| Input {
            household_id,
            from: "2026-01-01".into(),
            through: "2026-02-01".into(),
            include_pending,
        };
        let result = execute(&pool, member_id, input(false)).await.unwrap();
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
        let result = execute(&pool, member_id, input(true)).await.unwrap();
        assert_eq!(
            result["totals"],
            json!({"amount_yen": 1000, "purchase_count": 2, "item_count": 3, "adjustment_yen": -20})
        );
        assert_eq!(result["by_month"][1]["month"], "2026-02");
        assert_eq!(result["by_recorded_payer_kind"][1]["payer_kind"], "unknown");
        assert_eq!(result["by_recorded_payer_kind"][1]["amount_yen"], 120);
        assert_eq!(result["by_review_status"][1]["review_status"], "pending");
        assert_eq!(result["by_category"][1]["category_id"], Value::Null);

        let query = || ExportQuery {
            from: "2026-01-01".into(),
            through: "2026-02-01".into(),
            include_pending: true,
        };
        let export = export_report(&pool, member_id, household_id, query()).await;
        assert_eq!(export.status(), StatusCode::OK);
        let body = axum::body::to_bytes(export.into_body(), 65_536)
            .await
            .unwrap();
        let exported: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(exported, result);

        let denied = export_report(&pool, Uuid::from_u128(4), household_id, query()).await;
        assert_eq!(denied.status(), StatusCode::NOT_FOUND);
        postgres.terminate().await.unwrap();
    }
}
