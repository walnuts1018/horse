use std::sync::Arc;

use horse_graphql_api::encode_household_id;
use horse_postgres_common::PgPool;
use household_postgres::create_household::{McpCreateHouseholdError, create_household_for_mcp};
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use url::Url;
use uuid::Uuid;

use super::VerifiedMcpActor;

pub(super) const NAME: &str = "create_household";

pub(super) fn tool() -> Tool {
    Tool::new(
        NAME,
        "Create one new household owned by the signed-in user. This does not invite anyone or move existing records. Confirm the intended name with the user and supply a new UUID for the idempotency_key; reuse that UUID only when retrying the same creation.",
        Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("required".into(), json!(["name", "idempotency_key"])),
            ("additionalProperties".into(), json!(false)),
            (
                "properties".into(),
                json!({
                    "name": {"type":"string","minLength":1,"maxLength":120},
                    "idempotency_key": {"type":"string","format":"uuid"},
                }),
            ),
        ])),
    )
    .with_annotations(
        ToolAnnotations::new()
            .read_only(false)
            .destructive(false)
            .idempotent(true)
            .open_world(false),
    )
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{"type":"oauth2","scopes":[]}]),
    )])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    name: String,
    idempotency_key: Uuid,
}

pub(super) async fn execute(
    pool: &PgPool,
    origin: &Url,
    actor: &VerifiedMcpActor,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input: Input = serde_json::from_value(Value::Object(args.unwrap_or_default()))
        .map_err(|_| ErrorData::invalid_params("Provide name and a UUID idempotency_key.", None))?;
    let created = create_household_for_mcp(pool, &actor.0, input.name, input.idempotency_key)
        .await
        .map_err(|error| tool_error(origin, error))?;
    let app_id = encode_household_id(created.household_id);
    let url = origin
        .join(&format!("/households/{}", app_id.as_str()))
        .map_err(|_| ErrorData::internal_error("Household URL is not configured.", None))?;
    Ok(CallToolResult::structured(json!({
        "household_id": created.household_id,
        "name": created.name,
        "created": created.created,
        "household_url": url.as_str(),
    })))
}

fn tool_error(origin: &Url, error: McpCreateHouseholdError) -> ErrorData {
    match error {
        McpCreateHouseholdError::LoginRequired => ErrorData::invalid_params(
            "Sign in to Horse Web once with the same ZITADEL account, then try again.",
            Some(json!({
                "code": "HORSE_LOGIN_REQUIRED",
                "login_url": origin.join("/auth/login").ok().as_ref().map(Url::as_str),
            })),
        ),
        McpCreateHouseholdError::InvalidInput => ErrorData::invalid_params(
            "Provide a household name of 1 to 120 characters and a non-nil UUID idempotency_key.",
            None,
        ),
        McpCreateHouseholdError::Conflict => ErrorData::invalid_params(
            "This operation key has already been used for a household with a different name.",
            Some(json!({"code": "IDEMPOTENCY_CONFLICT"})),
        ),
        McpCreateHouseholdError::ReplayUnavailable => ErrorData::invalid_params(
            "The previously created household is no longer available. This retry did not create another household.",
            Some(json!({"code": "HOUSEHOLD_UNAVAILABLE"})),
        ),
        error => {
            tracing::error!(?error, "MCP household creation failed");
            ErrorData::internal_error("Household creation is unavailable.", None)
        }
    }
}

#[cfg(test)]
#[path = "mcp_household_creation_db_test.rs"]
mod tests;
