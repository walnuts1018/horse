use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use diesel_async::AsyncConnection;
use horse_postgres_common::PgPool;
use household_postgres::mcp_grants::{self, McpScope, OAuthIdentity};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult, MetaObject,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

#[path = "mcp_oauth.rs"]
pub(crate) mod oauth;
#[path = "mcp_read_tools.rs"]
mod read_tools;
pub use oauth::McpOAuth;
use oauth::{OAuthError, READ_SCOPE};

struct ReadOnlyHorse(horse_graphql_api::Schema, PgPool);

#[derive(Clone, Serialize)]
struct HouseholdContext {
    household_id: Uuid,
    name: String,
    #[serde(skip)]
    actor_id: Uuid,
}

#[derive(Clone)]
struct AuthorizedHouseholds(Vec<HouseholdContext>);

#[derive(Clone)]
struct McpState {
    oauth: McpOAuth,
    pool: PgPool,
}

impl ServerHandler for ReadOnlyHorse {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("horse", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            read_tools::READ_TOOLS.iter().map(mcp_tool).collect(),
        ))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        read_tools::READ_TOOLS
            .iter()
            .find(|tool| tool.name == name)
            .map(mcp_tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let tool = read_tools::READ_TOOLS
            .iter()
            .find(|tool| tool.name == request.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown tool", None))?;
        let households = context
            .extensions
            .get::<Parts>()
            .and_then(|parts| parts.extensions.get::<AuthorizedHouseholds>())
            .ok_or_else(|| ErrorData::internal_error("Household context unavailable", None))?;

        Ok(read_tools::execute(
            &self.0,
            &self.1,
            &households.0,
            tool.parameters,
            request.arguments,
        )
        .await?
        .into())
    }
}

fn mcp_tool(tool: &read_tools::ReadTool) -> Tool {
    Tool::new(
        tool.name,
        tool.description,
        Arc::new(tool.parameters.input_schema()),
    )
    .with_annotations(ToolAnnotations::new().read_only(true).open_world(false))
    .with_meta(MetaObject(serde_json::Map::from_iter([(
        "securitySchemes".into(),
        json!([{ "type": "oauth2", "scopes": [READ_SCOPE] }]),
    )])))
}

pub(crate) fn router(
    pool: PgPool,
    oauth: Option<McpOAuth>,
    schema: horse_graphql_api::Schema,
) -> Router {
    let Some(oauth) = oauth else {
        return Router::new();
    };
    let host = oauth
        .resource()
        .host_str()
        .expect("MCP resource has a host");
    // Agent Routerは転送時にHostを内部接続先に書き換えるため、既知の内部名も許可する。
    let allowed_hosts =
        [host, oauth.backend_host()].map(|host| host.trim_start_matches('[').trim_end_matches(']'));
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(allowed_hosts)
        .enforce_origin_validation()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(64 * 1024);
    let read_pool = pool.clone();
    let service = StreamableHttpService::new(
        move || Ok(ReadOnlyHorse(schema.clone(), read_pool.clone())),
        Arc::new(NeverSessionManager::default()),
        config,
    );
    Router::new()
        .route_service("/mcp", service)
        .route_layer(middleware::from_fn_with_state(
            McpState {
                oauth: oauth.clone(),
                pool,
            },
            authenticate,
        ))
        .merge(
            Router::new()
                .route(
                    "/.well-known/oauth-protected-resource/mcp",
                    get(protected_resource_metadata),
                )
                .with_state(oauth),
        )
}

async fn protected_resource_metadata(State(oauth): State<McpOAuth>) -> impl IntoResponse {
    (
        [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
        Json(json!({
            "resource": oauth.resource().as_str(),
            "authorization_servers": [oauth.issuer()],
            "scopes_supported": [READ_SCOPE],
            "bearer_methods_supported": ["header"],
        })),
    )
}

async fn authenticate(State(state): State<McpState>, mut request: Request, next: Next) -> Response {
    let oauth = &state.oauth;
    let Some(token) = bearer(request.headers()) else {
        return challenge(oauth, StatusCode::UNAUTHORIZED, None);
    };
    let identity = match oauth.verify_read_token(token).await {
        Ok(identity) => identity,
        Err(OAuthError::InvalidToken) => {
            return challenge(oauth, StatusCode::UNAUTHORIZED, Some("invalid_token"));
        }
        Err(OAuthError::InsufficientScope) => {
            return challenge(oauth, StatusCode::FORBIDDEN, Some("insufficient_scope"));
        }
        Err(OAuthError::Unavailable) => {
            tracing::warn!("MCP OAuth JWKS unavailable");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let households = match granted_households(&state.pool, &identity).await {
        Ok(households) if !households.is_empty() => households,
        Ok(_) => {
            let identity = OAuthIdentity {
                issuer: &identity.issuer,
                subject: &identity.subject,
                client_id: &identity.client_id,
            };
            if mcp_grants::observe_client(&state.pool, &identity)
                .await
                .is_err()
            {
                tracing::warn!("MCP client observation unavailable");
            }
            return StatusCode::FORBIDDEN.into_response();
        }
        Err(_) => {
            tracing::warn!("MCP household authorization unavailable");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    request.headers_mut().remove(header::AUTHORIZATION);
    request.headers_mut().remove(header::COOKIE);
    request
        .extensions_mut()
        .insert(AuthorizedHouseholds(households));
    request.extensions_mut().insert(identity);
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn granted_households(
    pool: &PgPool,
    identity: &oauth::VerifiedOAuthIdentity,
) -> Result<Vec<HouseholdContext>, ()> {
    let mut conn = pool.get().await.map_err(|_| ())?;
    let identity = OAuthIdentity {
        issuer: &identity.issuer,
        subject: &identity.subject,
        client_id: &identity.client_id,
    };
    let households = (*conn)
        .transaction::<_, diesel::result::Error, _>(async |conn| {
            mcp_grants::list_authorized(conn, &identity, McpScope::Read).await
        })
        .await
        .map_err(|_| ())?;
    Ok(households
        .into_iter()
        .map(|household| HouseholdContext {
            household_id: household.household_id,
            name: household.name,
            actor_id: household.actor_id,
        })
        .collect())
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    (values.next().is_none()
        && scheme.eq_ignore_ascii_case("Bearer")
        && (1..=8192).contains(&token.len()))
    .then_some(token)
}

fn challenge(oauth: &McpOAuth, status: StatusCode, error: Option<&'static str>) -> Response {
    let mut value = format!(
        r#"Bearer resource_metadata="{}", scope="{READ_SCOPE}""#,
        oauth.metadata().as_str()
    );
    if let Some(error) = error {
        value.push_str(&format!(r#", error="{error}""#));
    }
    (
        status,
        [
            (header::WWW_AUTHENTICATE, value),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
    )
        .into_response()
}

#[cfg(test)]
#[path = "mcp_oauth_test.rs"]
mod tests;
