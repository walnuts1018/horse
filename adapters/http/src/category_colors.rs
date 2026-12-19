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
use serde::Deserialize;
use serde_json::{Value, json};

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
    match category_color::list(&state.pool, household, actor.member_id).await {
        Ok(rows) => no_store(json!({"colors": rows.into_iter().map(to_json).collect::<Vec<_>>()})),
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
    let color = match change.chart_color {
        Value::Null => None,
        Value::Number(color) => match color.as_i64() {
            Some(index @ 0..=5) => Some(index as i16),
            _ => return StatusCode::BAD_REQUEST.into_response(),
        },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match category_color::set(&state.pool, household, actor.member_id, id, color).await {
        Ok(row) => no_store(to_json(row)),
        Err(error) => failure(error),
    }
}

fn to_json(row: CategoryColor) -> Value {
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
