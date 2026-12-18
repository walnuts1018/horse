use std::sync::Arc;

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, header, request::Parts},
    middleware::Next,
    response::Response,
};
use horse_postgres_common::PgPool;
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

#[path = "mcp_gateway.rs"]
pub(crate) mod gateway;
#[path = "mcp_pending_purchase_tool.rs"]
mod pending_purchase_tool;
#[path = "mcp_pomerium_assertion.rs"]
mod pomerium_assertion;
#[path = "mcp_read_tools.rs"]
mod read_tools;

struct Horse {
    schema: horse_graphql_api::Schema,
    pool: PgPool,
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
struct VerifiedMcpActor(String);

impl ServerHandler for Horse {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("horse", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = read_tools::READ_TOOLS
            .iter()
            .map(mcp_tool)
            .chain(std::iter::once(pending_purchase_tool::tool()))
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        if name == pending_purchase_tool::NAME {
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
        if request.name == pending_purchase_tool::NAME {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(pending_purchase_tool::execute(
                &self.pool,
                actor,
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

fn mcp_tool(tool: &read_tools::ReadTool) -> Tool {
    Tool::new(
        tool.name,
        tool.description,
        Arc::new(tool.parameters.input_schema()),
    )
    .with_annotations(ToolAnnotations::new().read_only(true).open_world(false))
    .with_meta(MetaObject(serde_json::Map::from_iter([(
        "securitySchemes".into(),
        json!([{ "type": "oauth2", "scopes": [] }]),
    )])))
}

fn tool_service_router(
    pool: PgPool,
    schema: horse_graphql_api::Schema,
    hosts: [&str; 2],
) -> Router {
    let allowed_hosts = hosts.map(|host| host.trim_start_matches('[').trim_end_matches(']'));
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(allowed_hosts)
        .enforce_origin_validation()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(64 * 1024);
    let service = StreamableHttpService::new(
        move || {
            Ok(Horse {
                schema: schema.clone(),
                pool: pool.clone(),
            })
        },
        Arc::new(NeverSessionManager::default()),
        config,
    );
    Router::new().route_service("/mcp", service)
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
