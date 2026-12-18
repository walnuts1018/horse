use std::{io, time::Duration};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use diesel_async::AsyncConnection;
use horse_auth::SESSION_COOKIE_NAME;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;

use crate::{
    ApiState, McpOAuth, cookie_value, mcp::oauth::LINK_SCOPE, mcp_link_store as store, same_origin,
};

const CALLBACK_PATH: &str = "/auth/mcp-link/callback";
const MAX_TOKEN_RESPONSE: usize = 32 * 1024;

#[derive(Clone)]
pub struct McpAccountLink {
    oauth: McpOAuth,
    authorization_endpoint: Url,
    token_endpoint: Url,
    redirect_uri: Url,
    frontend_origin: Url,
    client_id: String,
    client_secret: String,
    http: reqwest::Client,
}

impl McpAccountLink {
    pub fn new(
        oauth: McpOAuth,
        public_origin: &str,
        frontend_origin: &str,
        client_id: String,
        client_secret: String,
    ) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "Invalid MCP link settings");
        let is_valid_url = |value: &str, origin_only: bool| {
            Url::parse(value).ok().filter(|url| {
                url.scheme() == "https"
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none()
                    && (!origin_only || url.path() == "/")
            })
        };
        if client_id.trim().is_empty()
            || client_id.len() > 512
            || client_secret.is_empty()
            || client_secret.len() > 4096
        {
            return Err(invalid());
        }
        let mut issuer = is_valid_url(oauth.issuer(), false).ok_or_else(invalid)?;
        if !issuer.path().ends_with('/') {
            let path = format!("{}/", issuer.path());
            issuer.set_path(&path);
        }
        let redirect_uri = is_valid_url(public_origin, true)
            .and_then(|url| url.join(CALLBACK_PATH).ok())
            .ok_or_else(invalid)?;
        let frontend_origin = is_valid_url(frontend_origin, true).ok_or_else(invalid)?;
        let http = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(io::Error::other)?;
        Ok(Self {
            oauth,
            authorization_endpoint: issuer.join("oauth/authorize").map_err(io::Error::other)?,
            token_endpoint: issuer.join("oauth/token").map_err(io::Error::other)?,
            redirect_uri,
            frontend_origin,
            client_id,
            client_secret,
            http,
        })
    }

    fn authorize(&self, state: &str, verifier: &str) -> Url {
        let mut url = self.authorization_endpoint.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", self.redirect_uri.as_str())
            .append_pair("resource", self.oauth.resource().as_str())
            .append_pair("scope", LINK_SCOPE)
            .append_pair("state", state)
            .append_pair(
                "code_challenge",
                &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
            )
            .append_pair("code_challenge_method", "S256");
        url
    }

    async fn exchange(&self, code: &str, verifier: &str) -> Option<String> {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "authorization_code")
            .append_pair("client_id", &self.client_id)
            .append_pair("client_secret", &self.client_secret)
            .append_pair("redirect_uri", self.redirect_uri.as_str())
            .append_pair("resource", self.oauth.resource().as_str())
            .append_pair("code", code)
            .append_pair("code_verifier", verifier)
            .finish();
        let mut response = self
            .http
            .post(self.token_endpoint.clone())
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if chunk.len() > MAX_TOKEN_RESPONSE - bytes.len() {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        let token: Token = serde_json::from_slice(&bytes).ok()?;
        if !token.token_type.eq_ignore_ascii_case("bearer") {
            return None;
        }
        let verified = self
            .oauth
            .verify_link_token(&token.access_token, &self.client_id)
            .await
            .ok()?;
        (!verified.subject.trim().is_empty()
            && verified.subject.len() <= 512
            && !verified.subject.contains('\0'))
        .then_some(verified.subject)
    }

    fn return_to_settings(&self, household: Uuid, success: bool) -> Response {
        let mut url = self.frontend_origin.clone();
        let household = horse_graphql_api::encode_household_id(household);
        url.set_path(&format!("/households/{}/settings", household.as_str()));
        url.query_pairs_mut()
            .append_pair("tab", "members")
            .append_pair("mcpLink", if success { "success" } else { "failed" });
        (StatusCode::SEE_OTHER, [(header::LOCATION, url.as_str())]).into_response()
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    token_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartLink {
    household_id: async_graphql::ID,
}

#[derive(Deserialize)]
pub(super) struct Callback {
    state: String,
    code: Option<String>,
    error: Option<String>,
    iss: Option<String>,
}

pub(super) async fn status(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let result: Result<Response, StatusCode> = async {
        let link = configured(&state)?;
        let session = session_hash(&headers)?;
        let mut conn = state.pool.get().await.map_err(unavailable)?;
        let row = store::status(&mut conn, &session, link.oauth.issuer())
            .await
            .map_err(unavailable)?
            .ok_or(StatusCode::UNAUTHORIZED)?;
        Ok(Json(json!({"linked": row.linked})).into_response())
    }
    .await;
    private_response(result)
}

pub(super) async fn start(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(input): Json<StartLink>,
) -> Response {
    let result: Result<Response, StatusCode> = async {
        let link = configured(&state)?;
        check_origin(&state, &headers)?;
        let session = session_hash(&headers)?;
        let household = horse_graphql_api::decode_household_id(&input.household_id)
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        let nonce = random_string();
        let verifier = random_string();
        let state_hash = Sha256::digest(&nonce);
        let attempt = store::LinkAttempt {
            session: &session,
            nonce: &state_hash,
        };
        let mut conn = state.pool.get().await.map_err(unavailable)?;
        let saved = conn
            .transaction(async |conn| store::start(conn, &attempt, household, &verifier).await)
            .await
            .map_err(unavailable)?;
        if !saved {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(
            Json(json!({"authorizationUrl": link.authorize(&nonce, &verifier).as_str()}))
                .into_response(),
        )
    }
    .await;
    private_response(result)
}

pub(super) async fn callback(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Query(query): Query<Callback>,
) -> Response {
    let result: Result<Response, StatusCode> = async {
        let link = configured(&state)?;
        let session = session_hash(&headers)?;
        if URL_SAFE_NO_PAD
            .decode(&query.state)
            .map(|bytes| bytes.len())
            != Ok(32)
            || query
                .iss
                .as_deref()
                .is_some_and(|issuer| link.oauth.issuer() != issuer)
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        let nonce = Sha256::digest(&query.state);
        let attempt = store::LinkAttempt {
            session: &session,
            nonce: &nonce,
        };
        let claimed = {
            let mut conn = state.pool.get().await.map_err(unavailable)?;
            store::claim(&mut conn, &attempt)
                .await
                .map_err(unavailable)?
        };
        let claimed = claimed.ok_or(StatusCode::BAD_REQUEST)?;
        let fail = || link.return_to_settings(claimed.household_id, false);
        let Some(code) = query
            .code
            .filter(|code| !code.is_empty() && code.len() <= 4096)
        else {
            return Ok(fail());
        };
        if query.error.is_some() {
            return Ok(fail());
        }
        let Some(subject) = link.exchange(&code, &claimed.verifier).await else {
            return Ok(fail());
        };
        let mut conn = state.pool.get().await.map_err(unavailable)?;
        let saved = conn
            .transaction(async |conn| {
                store::finish(conn, &attempt, link.oauth.issuer(), &subject).await
            })
            .await
            .map_err(unavailable)?;
        Ok(link.return_to_settings(claimed.household_id, saved))
    }
    .await;
    private_response(result)
}

pub(super) async fn unlink(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let result: Result<Response, StatusCode> = async {
        let link = configured(&state)?;
        check_origin(&state, &headers)?;
        let session = session_hash(&headers)?;
        let mut conn = state.pool.get().await.map_err(unavailable)?;
        let deleted = conn
            .transaction(async |conn| store::unlink(conn, &session, link.oauth.issuer()).await)
            .await
            .map_err(unavailable)?;
        if !deleted {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(StatusCode::NO_CONTENT.into_response())
    }
    .await;
    private_response(result)
}

fn configured(state: &ApiState) -> Result<&McpAccountLink, StatusCode> {
    if state.config.auth.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    state
        .config
        .mcp_account_link
        .as_ref()
        .ok_or(StatusCode::NOT_FOUND)
}

fn check_origin(state: &ApiState, headers: &HeaderMap) -> Result<(), StatusCode> {
    if same_origin(headers, &state.config) {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

fn session_hash(headers: &HeaderMap) -> Result<[u8; 32], StatusCode> {
    let session = headers
        .get(header::COOKIE)
        .and_then(|cookie| cookie.to_str().ok())
        .and_then(|cookie| cookie_value(cookie, SESSION_COOKIE_NAME))
        .filter(|token| !token.is_empty())
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok(Sha256::digest(session).into())
}

fn random_string() -> String {
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    URL_SAFE_NO_PAD.encode([*first.as_bytes(), *second.as_bytes()].concat())
}

fn unavailable(_: impl std::fmt::Debug) -> StatusCode {
    tracing::warn!("MCP account link database unavailable");
    StatusCode::SERVICE_UNAVAILABLE
}

fn private_response(result: Result<Response, StatusCode>) -> Response {
    let mut response = result.unwrap_or_else(IntoResponse::into_response);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}
