use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use catalog_postgres::{
    category::CategoryWorkflowError,
    category_color::{self, CategoryColor},
};
use horse_graphql_api::node_id::{NodeKind, decode_category_id, encode};
use horse_postgres_common::PgPool;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ApiState, SessionPrincipal, decode_household_id};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    category_id: String,
    chart_color: Value,
}

pub(super) async fn list(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
) -> Response {
    let Some(household) = decode_household_id(&household) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match list_payload(&state.pool, household, actor.member_id).await {
        Ok(payload) => no_store(payload),
        Err(error) => failure(error),
    }
}

pub(super) async fn change(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
    Json(change): Json<Change>,
) -> Response {
    let (Some(household), Some(id)) = (
        decode_household_id(&household),
        decode_category_id(&change.category_id),
    ) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(color) = parse_color(&change.chart_color) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match category_color::set(&state.pool, household, actor.member_id, id, color).await {
        Ok(row) => no_store(to_json(row)),
        Err(error) => failure(error),
    }
}

pub(super) async fn list_payload(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
) -> Result<Value, CategoryWorkflowError> {
    let rows = category_color::list(pool, household, actor).await?;
    Ok(json!({"colors": rows.into_iter().map(to_json).collect::<Vec<_>>()}))
}

pub(super) fn parse_color(color: &Value) -> Option<Option<i16>> {
    match color {
        Value::Null => Some(None),
        Value::Number(color) => match color.as_i64() {
            Some(index @ 0..=5) => Some(Some(index as i16)),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn to_json(row: CategoryColor) -> Value {
    json!({"category_id": encode(NodeKind::Category, row.id).as_str(), "chart_color": row.chart_color})
}

fn no_store(payload: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(payload)).into_response()
}

fn failure(error: CategoryWorkflowError) -> Response {
    match error {
        CategoryWorkflowError::NotAMember | CategoryWorkflowError::CategoryNotFound => {
            StatusCode::NOT_FOUND.into_response()
        }
        error => {
            tracing::warn!(?error, "Could not update or read the category color");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
