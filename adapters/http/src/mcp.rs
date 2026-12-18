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

#[path = "mcp_gateway.rs"]
pub(crate) mod gateway;
#[path = "mcp_oauth.rs"]
pub(crate) mod oauth;
#[path = "mcp_read_tools.rs"]
mod read_tools;
pub use oauth::McpOAuth;
use oauth::{OAuthError, READ_SCOPE};

#[cfg(feature = "mcp-pending-write")]
#[path = "mcp_pending_purchase_tool.rs"]
mod pending_purchase_tool;

const PAIR_TOOL: &str = "pair_horse_account";

struct Horse {
    schema: horse_graphql_api::Schema,
    pool: PgPool,
    #[cfg(feature = "mcp-pending-write")]
    pending_write: bool,
}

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

impl ServerHandler for Horse {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("horse", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if _context.extensions.get::<Parts>().is_some_and(|parts| {
            parts
                .extensions
                .get::<gateway::GatewayOnboarding>()
                .is_some()
        }) {
            return Ok(ListToolsResult::with_all_items(vec![pairing_tool()]));
        }
        let tools = read_tools::READ_TOOLS
            .iter()
            .map(mcp_tool)
            .collect::<Vec<_>>();
        #[cfg(feature = "mcp-pending-write")]
        if self.pending_write
            && let Some(parts) = _context.extensions.get::<Parts>()
            && let Some(caller) = parts.extensions.get::<oauth::VerifiedOAuthIdentity>()
            && let Some(households) = parts.extensions.get::<AuthorizedHouseholds>()
            && pending_purchase_tool::can_list(&self.pool, caller, &households.0).await
        {
            let mut tools = tools;
            tools.push(pending_purchase_tool::tool());
            return Ok(ListToolsResult::with_all_items(tools));
        }
        Ok(ListToolsResult::with_all_items(tools))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        if name == PAIR_TOOL {
            return Some(pairing_tool());
        }
        #[cfg(feature = "mcp-pending-write")]
        if self.pending_write && name == pending_purchase_tool::NAME {
            return Some(pending_purchase_tool::tool());
        }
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
        let parts = context
            .extensions
            .get::<Parts>()
            .ok_or_else(|| ErrorData::internal_error("Household context unavailable", None))?;
        let households = parts
            .extensions
            .get::<AuthorizedHouseholds>()
            .ok_or_else(|| ErrorData::internal_error("Household context unavailable", None))?;

        if request.name == PAIR_TOOL {
            let identity = parts
                .extensions
                .get::<gateway::GatewayIdentity>()
                .ok_or_else(|| ErrorData::invalid_params("Gateway identity required", None))?;
            let onboarding = parts
                .extensions
                .get::<gateway::GatewayOnboarding>()
                .ok_or_else(|| {
                    ErrorData::invalid_params("The client is already connected", None)
                })?;
            if onboarding.linked {
                return Ok(CallToolResult::structured(json!({
                    "status": "household_access_required",
                    "horseUrl": onboarding.app_url.as_str(),
                }))
                .into());
            }
            return request_pairing(
                &self.pool,
                identity,
                onboarding.app_url.as_str(),
                request.arguments,
            )
            .await;
        }
        if households.0.is_empty() {
            return Err(ErrorData::invalid_params(
                "Approve the connection and grant household access in Horse",
                None,
            ));
        }

        #[cfg(feature = "mcp-pending-write")]
        if self.pending_write && request.name == pending_purchase_tool::NAME {
            let caller = parts
                .extensions
                .get::<oauth::VerifiedOAuthIdentity>()
                .ok_or_else(|| ErrorData::internal_error("OAuth context unavailable", None))?;
            return Ok(pending_purchase_tool::execute(
                &self.pool,
                caller,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }

        let tool = read_tools::READ_TOOLS
            .iter()
            .find(|tool| tool.name == request.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown tool", None))?;
        Ok(read_tools::execute(
            &self.schema,
            &self.pool,
            &households.0,
            tool.parameters,
            request.arguments,
        )
        .await?
        .into())
    }
}

fn pairing_tool() -> Tool {
    let schema = serde_json::Map::from_iter([
        ("type".to_owned(), json!("object")),
        (
            "properties".to_owned(),
            json!({"code": {"type": "string", "pattern": "^[0-9a-f]{64}$"}}),
        ),
        ("additionalProperties".to_owned(), json!(false)),
    ]);
    Tool::new(
        PAIR_TOOL,
        "Connect an unlinked account with a code from Horse. Omit the code for setup instructions.",
        Arc::new(schema),
    )
    .with_annotations(
        ToolAnnotations::new()
            .read_only(false)
            .destructive(false)
            .open_world(false),
    )
    .with_meta(MetaObject(serde_json::Map::from_iter([(
        "securitySchemes".into(),
        json!([{ "type": "oauth2", "scopes": [READ_SCOPE] }]),
    )])))
}

async fn request_pairing(
    pool: &PgPool,
    identity: &gateway::GatewayIdentity,
    app_url: &str,
    arguments: Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<CallToolResponse, ErrorData> {
    let invalid = || ErrorData::invalid_params("Invalid or expired connection code", None);
    if arguments.as_ref().is_none_or(serde_json::Map::is_empty) {
        return Ok(CallToolResult::structured(json!({
            "status": "connection_code_required",
            "horseUrl": app_url,
        }))
        .into());
    }
    let arguments = arguments.filter(|a| a.len() == 1).ok_or_else(invalid)?;
    let code = arguments
        .get("code")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(invalid)?;
    let identity = identity.oauth_identity();
    let pairing =
        household_postgres::mcp_pairing::McpPairing::new(pool.clone(), identity.issuer.to_owned())
            .map_err(|_| ErrorData::internal_error("Connection unavailable", None))?;
    pairing.submit(code, identity).await.map_err(|error| {
        use household_postgres::mcp_pairing::PairingError;
        match error {
            PairingError::Pool(_) | PairingError::Database(_) => {
                ErrorData::internal_error("Connection unavailable", None)
            }
            _ => invalid(),
        }
    })?;
    Ok(
        CallToolResult::structured(json!({"status": "approval_required", "horseUrl": app_url}))
            .into(),
    )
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

pub fn router(pool: PgPool, oauth: Option<McpOAuth>, schema: horse_graphql_api::Schema) -> Router {
    let pending_write =
        pending_write_enabled(std::env::var("HORSE_MCP_PENDING_WRITE").ok().as_deref());
    router_with_pending_write(pool, oauth, schema, pending_write)
}

fn pending_write_enabled(setting: Option<&str>) -> bool {
    cfg!(feature = "mcp-pending-write") && setting == Some("true")
}

fn router_with_pending_write(
    pool: PgPool,
    oauth: Option<McpOAuth>,
    schema: horse_graphql_api::Schema,
    pending_write: bool,
) -> Router {
    let Some(oauth) = oauth else {
        return Router::new();
    };
    let host = oauth
        .resource()
        .host_str()
        .expect("MCP resource has a host");
    tool_service_router(
        pool.clone(),
        schema,
        [host, oauth.backend_host()],
        pending_write,
    )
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
            .with_state((oauth, pending_write)),
    )
}

fn tool_service_router(
    pool: PgPool,
    schema: horse_graphql_api::Schema,
    hosts: [&str; 2],
    pending_write: bool,
) -> Router {
    let allowed_hosts = hosts.map(|host| host.trim_start_matches('[').trim_end_matches(']'));
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(allowed_hosts)
        .enforce_origin_validation()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(64 * 1024);
    #[cfg(not(feature = "mcp-pending-write"))]
    let _ = pending_write;
    let service = StreamableHttpService::new(
        move || {
            Ok(Horse {
                schema: schema.clone(),
                pool: pool.clone(),
                #[cfg(feature = "mcp-pending-write")]
                pending_write,
            })
        },
        Arc::new(NeverSessionManager::default()),
        config,
    );
    Router::new().route_service("/mcp", service)
}

async fn protected_resource_metadata(
    State((oauth, pending_write)): State<(McpOAuth, bool)>,
) -> impl IntoResponse {
    let mut scopes = vec![READ_SCOPE];
    if pending_write {
        scopes.push(McpScope::WritePending.oauth_scope());
    }
    (
        [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
        Json(json!({
            "resource": oauth.resource().as_str(),
            "authorization_servers": [oauth.issuer()],
            "scopes_supported": scopes,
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
    let caller = OAuthIdentity {
        issuer: &identity.issuer,
        subject: &identity.subject,
        client_id: &identity.client_id,
    };
    let households = match authorize_households(&state.pool, &caller).await {
        Ok(households) => households,
        Err(status) => return status.into_response(),
    };
    request.extensions_mut().insert(identity);
    run_authorized(request, next, households).await
}

async fn authorize_households(
    pool: &PgPool,
    identity: &OAuthIdentity<'_>,
) -> Result<AuthorizedHouseholds, StatusCode> {
    match granted_households(pool, identity).await {
        Ok(households) if !households.is_empty() => Ok(AuthorizedHouseholds(households)),
        Ok(_) => {
            if mcp_grants::observe_client(pool, identity).await.is_err() {
                tracing::warn!("MCP client observation unavailable");
            }
            Err(StatusCode::FORBIDDEN)
        }
        Err(_) => {
            tracing::warn!("MCP household authorization unavailable");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

async fn run_authorized(
    mut request: Request,
    next: Next,
    households: AuthorizedHouseholds,
) -> Response {
    request.headers_mut().remove(header::AUTHORIZATION);
    request.headers_mut().remove(header::COOKIE);
    request.extensions_mut().insert(households);
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn granted_households(
    pool: &PgPool,
    identity: &OAuthIdentity<'_>,
) -> Result<Vec<HouseholdContext>, ()> {
    let mut conn = pool.get().await.map_err(|_| ())?;
    let households = (*conn)
        .transaction::<_, diesel::result::Error, _>(async |conn| {
            mcp_grants::list_authorized(conn, identity, McpScope::Read).await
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
