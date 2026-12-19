use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use evidence_postgres::{
    document_memos::{Error, Memo},
    purchase_memos,
};
use serde::Deserialize;

use crate::{ApiState, SessionPrincipal, decode_relay_uuid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Update {
    expected_revision: i32,
    text: String,
}

pub(super) async fn read(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    respond(purchase_memos::read(&state.pool, purchase_id, principal.member_id).await)
}

pub(super) async fn update(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(form): Json<Update>,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    respond(
        purchase_memos::update(
            &state.pool,
            purchase_id,
            principal.member_id,
            form.expected_revision,
            form.text,
        )
        .await,
    )
}

fn respond(result: Result<Memo, Error>) -> Response {
    let response = match result {
        Ok(memo) => Json(memo.json()).into_response(),
        Err(Error::Invalid) => StatusCode::BAD_REQUEST.into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(Error::Unavailable | Error::Database(_)) => {
            tracing::warn!("Purchase memo storage is unavailable");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    };
    ([(header::CACHE_CONTROL, "private, no-store")], response).into_response()
}

#[cfg(test)]
#[path = "purchase_memo_db_test.rs"]
mod tests;
