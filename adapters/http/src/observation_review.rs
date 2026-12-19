use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use evidence_postgres::observation_ingestion::{
    self as storage, Action, Error, ObservationChange, ObservationListState, Principal,
};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal, decode_relay_uuid, with_no_store};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ReviewedState {
    Linked,
    Ignored,
}

#[derive(Deserialize)]
pub(super) struct Page {
    state: ReviewedState,
    after: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Unlink {
    observation_id: Uuid,
    purchase_id: Uuid,
    expected_version: String,
}

pub(super) async fn list(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Query(page): Query<Page>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    let principal = Principal {
        household_id,
        member_id: principal.member_id,
        subject: &principal.subject,
    };
    let status = match page.state {
        ReviewedState::Linked => ObservationListState::Linked,
        ReviewedState::Ignored => ObservationListState::Ignored,
    };
    respond(storage::list_by_state(&state.pool, principal, status, page.after, 40).await)
}

pub(super) async fn unlink(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(form): Json<Unlink>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    let principal = Principal {
        household_id,
        member_id: principal.member_id,
        subject: &principal.subject,
    };
    respond(
        storage::change_observation(
            &state.pool,
            principal,
            ObservationChange {
                observation_id: form.observation_id,
                expected_version: form.expected_version,
                agent_name: None,
                action: Action::Unlink(form.purchase_id),
            },
        )
        .await,
    )
}

fn respond(result: Result<Value, Error>) -> Response {
    with_no_store(match result {
        Ok(value) => Json(value).into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(Error::Pool | Error::Database(_) | Error::Document(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    })
}
