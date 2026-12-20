use std::sync::Arc;

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, header, request::Parts},
    middleware::Next,
    response::Response,
};
use horse_object_storage::ObjectStore;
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

#[path = "mcp_document_deletions.rs"]
mod document_deletions;
#[path = "mcp_document_download.rs"]
pub(crate) mod document_download;
#[path = "mcp_document_tools.rs"]
pub(crate) mod document_tools;
#[path = "mcp_evidence_memos.rs"]
mod evidence_memos;
#[path = "mcp_file_credentials.rs"]
mod file_credentials;
#[path = "mcp_gateway.rs"]
pub(crate) mod gateway;
#[path = "mcp_household_creation.rs"]
mod household_creation;
#[path = "mcp_household_invitations.rs"]
mod household_invitations;
#[path = "mcp_household_join.rs"]
mod household_join;
#[path = "mcp_household_membership_changes.rs"]
mod household_membership_changes;
#[path = "mcp_jwt_assertion.rs"]
mod jwt_assertion;
#[path = "mcp_management_tools.rs"]
mod management_tools;
#[path = "mcp_observation_tools.rs"]
pub(crate) mod observation_tools;
#[path = "mcp_pending_purchase_tool.rs"]
mod pending_purchase_tool;
#[path = "mcp_pending_review_reads.rs"]
pub(crate) mod pending_review_reads;
#[path = "mcp_purchase_merge_tools.rs"]
pub(crate) mod purchase_merge_tools;
#[path = "mcp_purchase_values.rs"]
mod purchase_values;
#[path = "mcp_read_contract.rs"]
mod read_contract;
#[path = "mcp_read_tools.rs"]
mod read_tools;
#[path = "mcp_receipt_upload.rs"]
pub(crate) mod receipt_upload;
#[path = "mcp_purchase_review_tools.rs"]
mod review_tools;
#[path = "mcp_statement_purchase_correction.rs"]
mod statement_purchase_correction;
#[path = "mcp_statement_reconciliation.rs"]
mod statement_reconciliation;
#[path = "mcp_timestamp_corrections.rs"]
mod timestamp_corrections;
#[path = "mcp_transfer_revisions.rs"]
mod transfer_revisions;
#[path = "mcp_update_purchase.rs"]
pub(crate) mod update_purchase_tool;

struct Horse {
    schema: horse_graphql_api::Schema,
    pool: PgPool,
    public_origin: url::Url,
    object_store: Option<Arc<ObjectStore>>,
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
        Ok(ListToolsResult::with_all_items(
            registered_tools().collect(),
        ))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        registered_tools().find(|tool| tool.name == name)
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
        if statement_purchase_correction::contains(&request.name) {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(statement_purchase_correction::execute(
                &self.pool,
                actor,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == statement_reconciliation::NAME {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(statement_reconciliation::targets(
                &self.schema,
                &self.pool,
                actor,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if observation_tools::contains(&request.name)
            && !observation_tools::uses_legacy_pagination(&request.name, request.arguments.as_ref())
        {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(observation_tools::execute(
                &self.pool,
                actor,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == household_creation::NAME {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(household_creation::execute(
                &self.pool,
                &self.public_origin,
                actor,
                request.arguments,
            )
            .await?
            .into());
        }
        if let Some(tool) = household_join::JoinTool::ALL
            .into_iter()
            .find(|tool| tool.name() == request.name)
        {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(tool
                .execute(&self.pool, &self.public_origin, actor, request.arguments)
                .await?
                .into());
        }
        if let Some(tool) = household_membership_changes::MembershipTool::ALL
            .into_iter()
            .find(|tool| tool.name() == request.name)
        {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(tool
                .execute(&self.pool, actor, &households.0, request.arguments)
                .await?
                .into());
        }
        if let Some(tool) = household_invitations::InvitationTool::ALL
            .into_iter()
            .find(|tool| tool.name() == request.name)
        {
            return Ok(tool
                .execute(
                    &self.schema,
                    &self.public_origin,
                    &households.0,
                    request.arguments,
                )
                .await?
                .into());
        }
        if request.name == crate::purchase_memo::MCP_UPDATE {
            return Ok(crate::purchase_memo::mcp_update(
                &self.pool,
                request.arguments,
                |household_id| {
                    households
                        .0
                        .iter()
                        .find(|household| household.household_id == household_id)
                        .map(|household| household.actor_id)
                },
            )
            .await?
            .into());
        }
        if evidence_memos::contains(&request.name) {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(evidence_memos::execute(
                &self.pool,
                actor,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == document_tools::UPDATE_METADATA {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(document_tools::update_mcp(
                &self.pool,
                actor,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if let Some(tool) = document_tools::DocumentTool::ALL
            .into_iter()
            .find(|tool| tool.name() == request.name)
        {
            return Ok(tool
                .call(&self.pool, &households.0, request.arguments)
                .await?
                .into());
        }
        if matches!(
            request.name.as_ref(),
            document_deletions::PREVIEW | document_deletions::DELETE
        ) {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(document_deletions::execute(
                &self.pool,
                self.object_store.as_deref(),
                actor,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == document_download::NAME {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(document_download::prepare(
                &self.pool,
                &self.public_origin,
                actor,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == document_download::EXPORT_NAME {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(document_download::prepare_export(
                &self.pool,
                &self.public_origin,
                actor,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == receipt_upload::NAME {
            let actor = parts
                .extensions
                .get::<VerifiedMcpActor>()
                .ok_or_else(|| ErrorData::internal_error("Verified actor unavailable", None))?;
            return Ok(receipt_upload::prepare(
                &self.pool,
                &self.public_origin,
                actor,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if pending_purchase_tool::contains(&request.name) {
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
        if request.name == update_purchase_tool::BATCH_NAME {
            return Ok(update_purchase_tool::propose_batch(
                &self.pool,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == update_purchase_tool::NAME {
            return Ok(update_purchase_tool::run(
                &self.schema,
                &self.pool,
                &households.0,
                request.arguments,
            )
            .await?
            .into());
        }
        if purchase_merge_tools::contains(&request.name) {
            return Ok(purchase_merge_tools::execute(
                &self.pool,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if crate::purchase_correction_approvals::NAMES.contains(&request.name.as_ref()) {
            return Ok(crate::purchase_correction_approvals::mcp(
                &self.pool,
                &request.name,
                request.arguments,
                |household_id| {
                    households
                        .0
                        .iter()
                        .find(|household| household.household_id == household_id)
                        .map(|household| household.actor_id)
                },
            )
            .await?
            .into());
        }
        if review_tools::contains(&request.name) {
            return Ok(review_tools::run(
                &self.pool,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if request.name == timestamp_corrections::NAME {
            return Ok(
                timestamp_corrections::run(&self.pool, &households.0, request.arguments)
                    .await?
                    .into(),
            );
        }
        if transfer_revisions::contains(&request.name) {
            return Ok(transfer_revisions::execute(
                &self.pool,
                &households.0,
                &request.name,
                request.arguments,
            )
            .await?
            .into());
        }
        if let Some(tool) = crate::merchant_aliases::McpTool::ALL
            .into_iter()
            .find(|tool| tool.name() == request.name)
        {
            return Ok(tool
                .execute(&self.pool, request.arguments, |household_id| {
                    households
                        .0
                        .iter()
                        .find(|household| household.household_id == household_id)
                        .map(|household| household.actor_id)
                })
                .await?
                .into());
        }
        if let Some(tool) = management_tools::ManagementTool::ALL
            .into_iter()
            .find(|tool| tool.name() == request.name)
        {
            return Ok(management_tools::execute(
                &self.schema,
                &self.pool,
                &households.0,
                tool,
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

fn registered_tools() -> impl Iterator<Item = Tool> {
    read_tools::READ_TOOLS
        .iter()
        .filter(|tool| tool.name != observation_tools::LIST_NAME)
        .map(mcp_tool)
        .chain(pending_purchase_tool::tools())
        .chain(std::iter::once(household_creation::tool()))
        .chain(
            household_membership_changes::MembershipTool::ALL
                .into_iter()
                .map(household_membership_changes::MembershipTool::tool),
        )
        .chain(
            household_join::JoinTool::ALL
                .into_iter()
                .map(household_join::JoinTool::tool),
        )
        .chain(
            household_invitations::InvitationTool::ALL
                .into_iter()
                .map(household_invitations::InvitationTool::tool),
        )
        .chain(evidence_memos::tools())
        .chain(std::iter::once(document_tools::update_metadata_tool()))
        .chain(document_deletions::tools())
        .chain(
            document_tools::DocumentTool::ALL
                .into_iter()
                .map(document_tools::DocumentTool::tool),
        )
        .chain(std::iter::once(crate::purchase_memo::mcp_tool()))
        .chain(std::iter::once(receipt_upload::tool()))
        .chain(std::iter::once(document_download::tool()))
        .chain(std::iter::once(document_download::export_tool()))
        .chain(review_tools::tools())
        .chain(purchase_merge_tools::tools())
        .chain(crate::purchase_correction_approvals::tools())
        .chain(std::iter::once(update_purchase_tool::tool()))
        .chain(std::iter::once(update_purchase_tool::batch_tool()))
        .chain(observation_tools::tools())
        .chain(std::iter::once(statement_reconciliation::tool()))
        .chain(statement_purchase_correction::tools())
        .chain(transfer_revisions::tools())
        .chain(std::iter::once(timestamp_corrections::tool()))
        .chain(
            crate::merchant_aliases::McpTool::ALL
                .into_iter()
                .map(crate::merchant_aliases::McpTool::tool),
        )
        .chain(
            management_tools::ManagementTool::ALL
                .into_iter()
                .map(management_tools::ManagementTool::tool),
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
        json!([{ "type": "oauth2", "scopes": [] }]),
    )])))
}

fn tool_service_router(
    pool: PgPool,
    schema: horse_graphql_api::Schema,
    hosts: [&str; 2],
    public_origin: url::Url,
    object_store: Option<Arc<ObjectStore>>,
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
                public_origin: public_origin.clone(),
                object_store: object_store.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observation_list_keeps_one_schema_for_both_pagination_contracts() {
        let tools = registered_tools().collect::<Vec<_>>();
        let names = tools
            .iter()
            .map(|tool| tool.name.as_ref())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(names.len(), tools.len());
        let listing = tools
            .iter()
            .find(|tool| tool.name == observation_tools::LIST_NAME)
            .expect("registered observation list");
        let props = listing.input_schema["properties"].as_object().unwrap();
        assert!(props.contains_key("first"));
        assert!(props.contains_key("limit"));
        let first = serde_json::Map::from_iter([("first".into(), json!(10))]);
        let limit = serde_json::Map::from_iter([("limit".into(), json!(25))]);
        assert!(observation_tools::uses_legacy_pagination(
            observation_tools::LIST_NAME,
            Some(&first),
        ));
        assert!(!observation_tools::uses_legacy_pagination(
            observation_tools::LIST_NAME,
            Some(&limit),
        ));
    }
}
