use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use evidence_postgres::document_memos::{self, Actor, Error, Update};
use horse_postgres_common::PgPool;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    ApiState, SessionPrincipal, decode_relay_uuid, require_household_member, with_no_store,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    search: Option<String>,
    after: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Edit {
    document_id: Uuid,
    expected_revision: i32,
    text: String,
}

pub(super) async fn list(
    State(state): State<ApiState>,
    Path(raw_household_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Query(filter): Query<Filter>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&raw_household_id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    with_no_store(list_web(&state.pool, household_id, principal.member_id, filter).await)
}

pub(super) async fn list_web(
    pool: &PgPool,
    household_id: Uuid,
    actor_id: Uuid,
    filter: Filter,
) -> Response {
    let search = filter.search.as_deref().unwrap_or_default().trim();
    if search.chars().count() > 240 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(mut conn) = pool.get().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if let Err(response) = require_household_member(&mut conn, household_id, actor_id).await {
        return response;
    }
    reply(
        document_memos::list_editable(&mut conn, household_id, actor_id, search, filter.after)
            .await,
    )
}

pub(super) async fn apply(
    State(state): State<ApiState>,
    Path(raw_household_id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(updates): Json<Vec<Edit>>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&raw_household_id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    let actor = Actor {
        member_id: principal.member_id,
        subject: &principal.subject,
    };
    with_no_store(apply_web(&state.pool, household_id, actor, updates).await)
}

pub(super) async fn apply_web(
    pool: &PgPool,
    household_id: Uuid,
    actor: Actor<'_>,
    updates: Vec<Edit>,
) -> Response {
    let updates = updates
        .into_iter()
        .map(|edit| Update {
            document_id: edit.document_id,
            expected_revision: edit.expected_revision,
            text: edit.text,
        })
        .collect();
    reply(
        document_memos::update(pool, Some(household_id), actor, updates)
            .await
            .map(|saved| json!({"saved": saved.len()})),
    )
}

fn reply(result: Result<Value, Error>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(Error::Invalid) => StatusCode::BAD_REQUEST.into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(Error::Unavailable | Error::Database(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
