use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use diesel::{
    sql_query,
    sql_types::{Binary, Text},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use horse_auth::SESSION_COOKIE_NAME;
use household_postgres::mcp_pairing::{McpPairing, PairingError};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{ApiState, cookie_value, mcp_link_store as store, same_origin};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct IssueRequest {
    household_id: async_graphql::ID,
}

#[derive(Deserialize)]
pub(super) struct PairingRequest {
    id: Uuid,
}

pub(super) async fn link_status(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let result = async {
        let (issuer, session) = actor(&state, &headers, false)?;
        let mut conn = state.pool.get().await.map_err(database_unavailable)?;
        let linked = store::status(&mut conn, &session, issuer)
            .await
            .map_err(database_unavailable)?
            .ok_or(StatusCode::UNAUTHORIZED)?
            .linked;
        Ok(Json(json!({ "linked": linked })))
    }
    .await;
    private(result)
}

pub(super) async fn unlink(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let result = async {
        let (issuer, session) = actor(&state, &headers, true)?;
        let mut conn = state.pool.get().await.map_err(database_unavailable)?;
        let unlinked = conn
            .transaction(async |conn| {
                sql_query(
                    "DELETE FROM mcp_oauth_pairings p USING oidc_sessions s \
                     WHERE s.token_hash = $1 AND s.expiry > clock_timestamp() \
                       AND p.issuer = $2 AND p.member_id = s.member_id",
                )
                .bind::<Binary, _>(session.as_slice())
                .bind::<Text, _>(issuer)
                .execute(conn)
                .await?;
                store::unlink(conn, &session, issuer).await
            })
            .await
            .map_err(database_unavailable)?;
        if !unlinked {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    private(result)
}

pub(super) async fn status(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let result = async {
        let (pairing, session) = service(&state, &headers, false)?;
        let row = pairing.status(&session).await.map_err(pairing_failure)?;
        Ok(Json(json!({
            "pairing": row.map(|p| json!({
                "id": p.id,
                "clientId": p.client_id,
                "expiresAt": p.expires_at.to_rfc3339(),
            })),
        })))
    }
    .await;
    private(result)
}

pub(super) async fn issue(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(input): Json<IssueRequest>,
) -> Response {
    let result = async {
        let (pairing, session) = service(&state, &headers, true)?;
        horse_graphql_api::decode_household_id(&input.household_id)
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        let issued = pairing.issue(&session).await.map_err(pairing_failure)?;
        Ok(Json(json!({
            "id": issued.id,
            "code": issued.code,
            "expiresAt": issued.expires_at.to_rfc3339(),
        })))
    }
    .await;
    private(result)
}

pub(super) async fn approve(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(input): Json<PairingRequest>,
) -> Response {
    let result = async {
        let (pairing, session) = service(&state, &headers, true)?;
        pairing
            .approve(&session, input.id)
            .await
            .map_err(pairing_failure)?;
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    private(result)
}

pub(super) async fn cancel(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(input): Json<PairingRequest>,
) -> Response {
    let result = async {
        let (pairing, session) = service(&state, &headers, true)?;
        pairing
            .cancel(&session, input.id)
            .await
            .map_err(pairing_failure)?;
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    private(result)
}

fn service(
    state: &ApiState,
    headers: &HeaderMap,
    mutating: bool,
) -> Result<(McpPairing, [u8; 32]), StatusCode> {
    let (issuer, session) = actor(state, headers, mutating)?;
    let pairing =
        McpPairing::new(state.pool.clone(), issuer.to_owned()).map_err(database_unavailable)?;
    Ok((pairing, session))
}

fn actor<'a>(
    state: &'a ApiState,
    headers: &HeaderMap,
    mutating: bool,
) -> Result<(&'a str, [u8; 32]), StatusCode> {
    let issuer = state
        .config
        .mcp_gateway_issuer
        .as_deref()
        .filter(|_| state.config.auth.is_some())
        .ok_or(StatusCode::NOT_FOUND)?;
    if mutating && !same_origin(headers, &state.config) {
        return Err(StatusCode::FORBIDDEN);
    }
    let session = headers
        .get(header::COOKIE)
        .and_then(|cookie| cookie.to_str().ok())
        .and_then(|cookie| cookie_value(cookie, SESSION_COOKIE_NAME))
        .filter(|token| !token.is_empty())
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok((issuer, Sha256::digest(session).into()))
}

fn pairing_failure(error: PairingError) -> StatusCode {
    match error {
        PairingError::InvalidInput => StatusCode::BAD_REQUEST,
        PairingError::SessionNotFound => StatusCode::UNAUTHORIZED,
        PairingError::Unavailable | PairingError::SubjectAlreadyLinked => StatusCode::CONFLICT,
        PairingError::Pool(_) | PairingError::Database(_) => database_unavailable(error),
    }
}

fn database_unavailable(_: impl std::fmt::Debug) -> StatusCode {
    tracing::warn!("MCP pairing database unavailable");
    StatusCode::SERVICE_UNAVAILABLE
}

fn private(result: Result<impl IntoResponse, StatusCode>) -> Response {
    let mut response = result
        .map(IntoResponse::into_response)
        .unwrap_or_else(IntoResponse::into_response);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}
