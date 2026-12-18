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
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
        ToolAnnotations,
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
pub use oauth::McpOAuth;
use oauth::{OAuthError, READ_SCOPE};

const CONTEXT_TOOL: &str = "get_household_context";

struct ReadOnlyHorse;

#[derive(Clone, Serialize)]
struct HouseholdContext {
    household_id: Uuid,
    name: String,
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
        Ok(ListToolsResult::with_all_items(vec![context_tool()]))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        (name == CONTEXT_TOOL).then(context_tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if request.name != CONTEXT_TOOL {
            return Err(ErrorData::invalid_params("Unknown tool", None));
        }
        if request
            .arguments
            .as_ref()
            .is_some_and(|args| !args.is_empty())
        {
            return Err(ErrorData::invalid_params(
                "This tool takes no arguments",
                None,
            ));
        }
        let households = context
            .extensions
            .get::<Parts>()
            .and_then(|parts| parts.extensions.get::<AuthorizedHouseholds>())
            .ok_or_else(|| ErrorData::internal_error("Household context unavailable", None))?;

        Ok(CallToolResult::structured(json!({
            "households": &households.0,
        }))
        .into())
    }
}

fn context_tool() -> Tool {
    Tool::new(
        CONTEXT_TOOL,
        "List the households the signed-in user currently belongs to.",
        Arc::new(serde_json::Map::from_iter([
            ("type".into(), json!("object")),
            ("properties".into(), json!({})),
            ("additionalProperties".into(), json!(false)),
        ])),
    )
    .with_annotations(ToolAnnotations::new().read_only(true).open_world(false))
    .with_meta(MetaObject(serde_json::Map::from_iter([(
        "securitySchemes".into(),
        json!([{ "type": "oauth2", "scopes": [READ_SCOPE] }]),
    )])))
}

pub(crate) fn router(pool: PgPool, oauth: Option<McpOAuth>) -> Router {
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
    let service = StreamableHttpService::new(
        || Ok(ReadOnlyHorse),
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
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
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
