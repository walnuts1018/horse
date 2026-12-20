use std::sync::Arc;

use cross_context_postgres::statement_purchase_correction::{self as workflow, Error, Intent};
use horse_graphql_api::node_id::{NodeKind, decode, encode};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor, observation_tools};

const PREVIEW: &str = "preview_statement_purchase_correction";
const APPLY: &str = "apply_statement_purchase_correction";

pub(super) fn contains(name: &str) -> bool {
    matches!(name, PREVIEW | APPLY)
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    [PREVIEW,APPLY].into_iter().map(|name| {
        let planning = name == PREVIEW;
        let schema = if planning {
            json!({"type":"object","additionalProperties":false,
                   "required":["household_id","purchase_id","expected_purchase_revision",
                               "observation_id","expected_observation_version","reason"],
                   "properties":{
                       "household_id":{"type":"string","format":"uuid"},
                       "purchase_id":{"type":"string","maxLength":100},
                       "expected_purchase_revision":{"type":"integer","minimum":1,"maximum":2147483646},
                       "observation_id":{"type":"string","format":"uuid"},
                       "expected_observation_version":{"type":"string","maxLength":73},
                       "reason":{"type":"string","minLength":1,"maxLength":500},
                   }})
        } else {
            json!({"type":"object","additionalProperties":false,
                   "required":["household_id","purchase_id","observation_id","preview_id","confirmed"],
                   "properties":{
                        "household_id":{"type":"string","format":"uuid"},
                        "purchase_id":{"type":"string","maxLength":100},
                        "observation_id":{"type":"string","format":"uuid"},
                        "preview_id":{"type":"string","format":"uuid"},
                        "confirmed":{"const":true,"description":"Set true only after the user approves the displayed correction and settlement impact in the MCP client."},
                   }})
        };
        let description = if planning {
            "Preview a refund correction for a confirmed legacy purchase with account and allocation snapshots. Requires an unmatched bank or card refund extracted from its original file, with an exact time and a location in that file. Purchases with the current item-level burden format and lines entered or imported without extraction are not supported. Provide revisions from get_purchase and list_unmatched_observations. Returns the signed JPY difference and before/after settlement. This does not create a correction, link the line, or transfer money. Show the preview to the user before applying."
        } else {
            "Apply the exact, unexpired statement refund correction preview after the user confirms in the MCP client. Only legacy purchases with account and allocation snapshots and a refund extracted from its original bank or card statement are supported. Supply its household, purchase and statement line. If the purchase, line, or settlement has changed, get and show a new preview. Records an accounting correction and attaches its evidence; it does not send money."
        };
        Tool::new(name,description,Arc::new(schema.as_object().expect("tool schema is an object").clone()))
            .with_annotations(ToolAnnotations::new().read_only(planning).destructive(!planning).idempotent(!planning).open_world(false))
            .with_meta(MetaObject(Map::from_iter([("securitySchemes".into(),json!([{"type":"oauth2","scopes":[]}]))])))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewArgs {
    household_id: Uuid,
    purchase_id: String,
    expected_purchase_revision: i64,
    observation_id: Uuid,
    expected_observation_version: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyArgs {
    household_id: Uuid,
    purchase_id: String,
    observation_id: Uuid,
    preview_id: Uuid,
    confirmed: bool,
}

fn purchase_id(input: &str) -> Result<Uuid, ErrorData> {
    if !input.is_empty()
        && input.len() <= 100
        && let Some(id) = decode(input, NodeKind::Purchase)
            .ok()
            .or_else(|| Uuid::parse_str(input).ok())
        && !id.is_nil()
    {
        return Ok(id);
    }
    Err(invalid("Use a purchase ID returned by Horse."))
}

pub(super) async fn execute(
    pool: &PgPool,
    caller: &VerifiedMcpActor,
    households: &[HouseholdContext],
    tool: &str,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let args = Value::Object(args.unwrap_or_default());
    let (purchase, mut result) = match tool {
        PREVIEW => {
            let input: PreviewArgs = serde_json::from_value(args)
                .map_err(|_| invalid("Invalid statement correction preview arguments."))?;
            let id = purchase_id(&input.purchase_id)?;
            observation_tools::validate_observation_version(
                input.observation_id,
                &input.expected_observation_version,
            )?;
            if !(1..i64::from(i32::MAX)).contains(&input.expected_purchase_revision)
                || !(1..=500).contains(&input.reason.trim().chars().count())
                || input.reason.chars().any(char::is_control)
            {
                return Err(invalid(
                    "Use the purchase's current revision and a correction reason of 1 to 500 characters.",
                ));
            }
            let principal = observation_tools::principal(caller, households, input.household_id)?;
            let preview = workflow::preview(
                pool,
                principal,
                Intent {
                    purchase_id: id,
                    expected_purchase_revision: input.expected_purchase_revision,
                    observation_id: input.observation_id,
                    expected_observation_version: input.expected_observation_version,
                    reason: input.reason.trim().to_owned(),
                },
            )
            .await
            .map_err(workflow_error)?;
            (
                id,
                serde_json::to_value(preview).map_err(|_| unavailable())?,
            )
        }
        APPLY => {
            let input: ApplyArgs = serde_json::from_value(args)
                .map_err(|_| invalid("Invalid statement correction apply arguments."))?;
            if !input.confirmed || input.preview_id.is_nil() || input.observation_id.is_nil() {
                return Err(invalid(
                    "A valid preview and explicit confirmation are required.",
                ));
            }
            let id = purchase_id(&input.purchase_id)?;
            let principal = observation_tools::principal(caller, households, input.household_id)?;
            let applied =
                workflow::apply(pool, principal, input.preview_id, id, input.observation_id)
                    .await
                    .map_err(workflow_error)?;
            let mut result = serde_json::to_value(&applied).map_err(|_| unavailable())?;
            result["correction_id"] =
                json!(encode(NodeKind::PurchaseCorrection, applied.correction_id).as_str());
            (id, result)
        }
        _ => return Err(invalid("Unknown statement correction tool.")),
    };
    result["summary"]["purchase_id"] = json!(encode(NodeKind::Purchase, purchase).as_str());
    result["applied"] = json!(tool == APPLY);
    Ok(CallToolResult::structured(result))
}

fn invalid(message: &'static str) -> ErrorData {
    ErrorData::invalid_params(message, None)
}

fn unavailable() -> ErrorData {
    ErrorData::internal_error(
        "The statement correction is unavailable. Try again later.",
        None,
    )
}

fn workflow_error(error: Error) -> ErrorData {
    match error {
        Error::NotFound => invalid(
            "The purchase or source is unavailable. Statement corrections only support confirmed legacy purchases with account and allocation snapshots, not purchases using the current item-level burden format.",
        ),
        Error::Conflict => invalid(
            "The purchase, statement or settlement changed, or the preview expired. Show a new preview before retrying.",
        ),
        Error::ObservationSuperseded => invalid(
            "The original statement has a newer line for this reference. Refresh unmatched observations and preview the current line before retrying.",
        ),
        Error::InvalidCorrection => invalid(
            "Use a bank or card refund extracted from its original file, with an exact time, a location in that file, and an amount within the refundable purchase balance. Manually entered or plain imported lines are not supported.",
        ),
        Error::PreviewLimit => invalid(
            "Too many active correction previews. Apply a current preview or wait for one to expire.",
        ),
        Error::Persistence | Error::Simulated(_) => unavailable(),
    }
}

#[cfg(test)]
#[path = "mcp_statement_purchase_correction_db_test.rs"]
mod db_tests;
