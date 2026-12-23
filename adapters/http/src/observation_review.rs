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

use crate::{
    ApiState, SessionPrincipal, decode_relay_uuid, mcp::observation_tools::observation_change,
    with_no_store,
};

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
    purchase_id: Option<Uuid>,
    transfer_id: Option<Uuid>,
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
    let action = match (form.purchase_id, form.transfer_id) {
        (Some(purchase), None) => Action::Unlink(purchase),
        (None, Some(transfer)) => Action::UnlinkTransfer(transfer),
        _ => return with_no_store(StatusCode::BAD_REQUEST.into_response()),
    };
    respond(
        storage::change_observation(
            &state.pool,
            principal,
            ObservationChange {
                observation_id: form.observation_id,
                expected_version: form.expected_version,
                agent_name: None,
                action,
            },
        )
        .await,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RestoreRequest {
    observation_id: Uuid,
    expected_version: String,
}

pub(super) async fn restore(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(request): Json<RestoreRequest>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    restore_web(
        &state.pool,
        Principal {
            household_id,
            member_id: principal.member_id,
            subject: &principal.subject,
        },
        request,
    )
    .await
}

pub(super) async fn restore_web(
    pool: &horse_postgres_common::PgPool,
    principal: Principal<'_>,
    request: RestoreRequest,
) -> Response {
    let Ok(change) = observation_change(
        request.observation_id,
        request.expected_version,
        None,
        Action::Restore,
    ) else {
        return with_no_store(StatusCode::BAD_REQUEST.into_response());
    };
    respond(storage::change_observation(pool, principal, change).await)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IgnoreRequest {
    Preview {
        document_id: Uuid,
        source_reference: String,
    },
    Apply {
        observation_id: Uuid,
        expected_version: String,
        reason: String,
    },
}

pub(super) async fn ignore(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(request): Json<IgnoreRequest>,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&id, "Household") else {
        return with_no_store(StatusCode::NOT_FOUND.into_response());
    };
    ignore_web(
        &state.pool,
        Principal {
            household_id,
            member_id: principal.member_id,
            subject: &principal.subject,
        },
        request,
    )
    .await
}

pub(super) async fn ignore_web(
    pool: &horse_postgres_common::PgPool,
    principal: Principal<'_>,
    request: IgnoreRequest,
) -> Response {
    let result = match request {
        IgnoreRequest::Preview {
            document_id,
            source_reference,
        } => storage::preview_ignore(pool, principal, document_id, &source_reference).await,
        IgnoreRequest::Apply {
            observation_id,
            expected_version,
            reason,
        } => {
            let Ok(change) = observation_change(
                observation_id,
                expected_version,
                None,
                Action::Ignore(reason),
            ) else {
                return with_no_store(StatusCode::BAD_REQUEST.into_response());
            };
            storage::change_observation(pool, principal, change).await
        }
    };
    respond(result)
}

fn respond(result: Result<Value, Error>) -> Response {
    with_no_store(match result {
        Ok(value) => Json(value).into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(Error::Pool | Error::Database(_) | Error::Document(_) | Error::Metadata(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    })
}
