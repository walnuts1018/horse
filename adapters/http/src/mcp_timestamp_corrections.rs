use std::sync::Arc;

use chrono::{DateTime, Utc};
use cross_context_postgres::purchase_timestamp_corrections::{
    self as timestamps, Actor, Error, MAX_CORRECTIONS, TimestampCorrection,
};
use horse_graphql_api::node_id::{self, NodeKind};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::HouseholdContext;

pub(super) const NAME: &str = "correct_purchase_timestamps";

pub(super) fn tool() -> Tool {
    Tool::new(
        NAME,
        "Correct only the time of confirmed purchases, within each purchase's existing Tokyo date. The timestamp must not be in the future. The purchase amounts, payers, allocations, and settlement cannot be edited through this tool. Show the planned timestamp changes for approval in the MCP client. For purchases with recorded adjustments, use update_purchase with intent propose_correction and time_only true, then preview and approve the proposal.",
        Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("additionalProperties".into(), json!(false)),
            ("required".into(), json!(["household_id", "corrections"])),
            ("properties".into(), json!({
                "household_id":{"type":"string","minLength":1,"maxLength":128},
                "corrections":{
                    "type":"array","minItems":1,"maxItems":MAX_CORRECTIONS,
                    "items":{
                        "type":"object","additionalProperties":false,
                        "required":["purchase_id","expected_revision","occurred_at"],
                        "properties":{
                            "purchase_id":{"type":"string","minLength":1,"maxLength":128},
                            "expected_revision":{"type":"integer","minimum":1},
                            "occurred_at":{"type":"string","format":"date-time","description":"RFC3339 date and time with UTC offset."},
                        },
                    },
                },
            })),
        ])),
    )
    .with_annotations(ToolAnnotations::new().read_only(false).destructive(false).idempotent(true).open_world(false))
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(), json!([{"type":"oauth2","scopes":[]}]),
    )])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    household_id: String,
    corrections: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    purchase_id: String,
    expected_revision: i64,
    occurred_at: String,
}

fn id(value: &str, kind: NodeKind) -> Result<Uuid, ErrorData> {
    node_id::decode(value, kind)
        .or_else(|_| Uuid::parse_str(value))
        .ok()
        .filter(|id| !id.is_nil())
        .ok_or_else(|| mcp_error(Error::InvalidInput))
}

pub(super) async fn run(
    pool: &PgPool,
    households: &[HouseholdContext],
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input = serde_json::from_value::<Input>(Value::Object(args.unwrap_or_default()))
        .map_err(|_| mcp_error(Error::InvalidInput))?;
    let household_id = id(&input.household_id, NodeKind::Household)?;
    let household = households
        .iter()
        .find(|row| row.household_id == household_id)
        .ok_or_else(|| mcp_error(Error::Forbidden))?;
    let requests = input
        .corrections
        .into_iter()
        .map(|row| {
            let occurred_at = DateTime::parse_from_rfc3339(&row.occurred_at)
                .map_err(|_| mcp_error(Error::InvalidInput))?
                .with_timezone(&Utc);
            Ok(TimestampCorrection {
                purchase_id: id(&row.purchase_id, NodeKind::Purchase)?,
                expected_revision: row.expected_revision,
                occurred_at,
            })
        })
        .collect::<Result<Vec<_>, ErrorData>>()?;
    let changes = timestamps::correct(
        pool,
        Actor {
            household_id,
            member_id: household.actor_id,
        },
        requests,
    )
    .await
    .map_err(mcp_error)?;
    let corrections = changes
        .into_iter()
        .map(|change| {
            json!({
                "purchase_id": node_id::encode(NodeKind::Purchase, change.purchase_id).as_str(),
                "revision": change.revision,
                "before_occurred_at": change.before_occurred_at,
                "before_date_precision": change.before_date_precision,
                "occurred_at": change.occurred_at,
                "date_precision": "DATE_TIME",
                "changed": change.changed,
            })
        })
        .collect::<Vec<_>>();
    Ok(CallToolResult::structured(
        json!({"corrections":corrections,"settlement_changed":false}),
    ))
}

fn mcp_error(error: Error) -> ErrorData {
    match error {
        Error::InvalidInput => ErrorData::invalid_params(
            "Provide unique purchase IDs, their current revisions, and an RFC3339 timestamp with offset.",
            Some(json!({"code":"INVALID_INPUT"})),
        ),
        Error::Forbidden => ErrorData::invalid_params(
            "The selected purchases are unavailable in this household.",
            Some(json!({"code":"UNAVAILABLE"})),
        ),
        Error::Conflict => ErrorData::invalid_params(
            "A purchase revision changed. Reload the selected purchases. Nothing was changed by this request.",
            Some(json!({"code":"REVISION_CONFLICT"})),
        ),
        Error::AdjustedPurchase => ErrorData::invalid_params(
            "A selected purchase has recorded adjustments. Use update_purchase with intent propose_correction and time_only true, then preview the proposal and apply it after approval. Nothing was changed.",
            Some(json!({"code":"UNSAFE_TIMESTAMP_CHANGE"})),
        ),
        Error::UnsafeChange => ErrorData::invalid_params(
            "Time-only changes must stay within the existing Tokyo purchase date, cannot be in the future, and cannot alter financial history or settlement. Nothing was changed.",
            Some(json!({"code":"UNSAFE_TIMESTAMP_CHANGE"})),
        ),
        Error::Persistence => {
            ErrorData::internal_error("Could not correct the purchase timestamps.", None)
        }
    }
}

#[cfg(test)]
#[path = "mcp_timestamp_corrections_db_test.rs"]
mod tests;
