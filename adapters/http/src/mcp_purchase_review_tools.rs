use std::sync::Arc;

use cross_context_postgres::mcp_purchase_reviews::{
    self, ExecuteRequest, INLINE_REVIEW_PURCHASES, MAX_REVIEW_ITEMS, MAX_REVIEW_PURCHASES,
    MAX_REVIEW_SUMMARY_BYTES, McpPurchaseReviewAction, McpReviewError, PreviewRequest, ReviewActor,
    ReviewTarget,
};
use horse_graphql_api::node_id::{NodeKind, decode, encode};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::HouseholdContext;

const LIST: &str = "list_reopenable_purchases";
const PREVIEW: &str = "preview_purchase_review";
const CONFIRM: &str = "confirm_purchases";
const REJECT: &str = "reject_purchases";
const DELETE: &str = "delete_pending_purchases";
const REOPEN: &str = "reopen_purchases";
const TOOL_NAMES: [&str; 6] = [LIST, PREVIEW, CONFIRM, REJECT, DELETE, REOPEN];

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    TOOL_NAMES.into_iter().filter_map(tool)
}

pub(super) fn contains(name: &str) -> bool {
    TOOL_NAMES.contains(&name)
}

pub(super) fn tool(name: &str) -> Option<Tool> {
    if name == LIST {
        let schema = json!({
            "type":"object", "additionalProperties":false, "required":["household_id"],
            "properties": {
                "household_id": {"type":"string","format":"uuid"},
                "cursor": {"type":"string","format":"uuid","description":"Use the previous page's next_cursor."},
                "limit": {"type":"integer","minimum":1,"maximum":INLINE_REVIEW_PURCHASES}
            }
        });
        return Some(build_tool(
            LIST,
            "List purchases that the current member can return to pending. Confirmations and rejections can be undone by their original reviewer only; eligible deleted pending purchases can be recovered by another member. Pass the returned purchase IDs and revisions to preview_purchase_review with action reopen.",
            schema,
            true,
        ));
    }
    let action = match name {
        PREVIEW => None,
        CONFIRM => Some(McpPurchaseReviewAction::Confirm),
        REJECT => Some(McpPurchaseReviewAction::Reject),
        DELETE => Some(McpPurchaseReviewAction::Delete),
        REOPEN => Some(McpPurchaseReviewAction::Reopen),
        _ => return None,
    };
    let name = TOOL_NAMES
        .into_iter()
        .find(|candidate| *candidate == name)?;
    let mut schema = json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "household_id": {"type": "string", "format": "uuid"},
            "purchases": {
                "type": "array", "minItems": 1, "maxItems": if matches!(action, Some(McpPurchaseReviewAction::Reject | McpPurchaseReviewAction::Delete | McpPurchaseReviewAction::Reopen)) { INLINE_REVIEW_PURCHASES } else { MAX_REVIEW_PURCHASES },
                "items": {
                    "type": "object", "additionalProperties": false,
                    "required": ["purchase_id", "revision"],
                    "properties": {
                        "purchase_id": {"type": "string", "description": "Purchase ID from Horse."},
                        "revision": {"type": "integer", "minimum": 1}
                    }
                }
            }
        }
    });
    let properties = schema["properties"].as_object_mut()?;
    if action.is_some() {
        properties.insert(
            "preview_id".into(),
            json!({"type":"string", "format":"uuid"}),
        );
        properties.insert("total_yen".into(), json!({"type":"integer"}));
        properties.insert("selection_fingerprint".into(), json!({
            "type": "string", "pattern": "^[0-9a-f]{64}$",
            "description": "Use only when returned in execution_arguments instead of purchases.",
        }));
        properties.insert("summary".into(), json!({
            "type":"string", "maxLength":MAX_REVIEW_SUMMARY_BYTES,
            "description":"Show this summary to the user in the client approval UI. Copy it exactly from preview_purchase_review.",
        }));
        properties["purchases"]["description"] =
            json!("Pass the preview's purchases or its selection_fingerprint, not both.");
        schema["required"] = json!(["household_id", "preview_id", "total_yen", "summary"]);
    } else {
        properties.insert(
            "action".into(),
            json!({"type":"string","enum":["confirm","reject","delete","reopen"]}),
        );
        properties.insert("agent_display_name".into(), json!({
            "type":"string","maxLength":240,"description":"Optional, self-reported name of the requesting AI application.",
        }));
        schema["required"] = json!(["household_id", "purchases", "action"]);
    }
    let description = match action {
        None => {
            "Preview the count, total, and separate changes to confirmed settlement and pending purchases, including pending amounts with an unknown payer. Batches over 25 are only available when confirming purchases with a recorded payer. No purchases are changed. Show the returned summary and require approval in the MCP client before passing execution_arguments to the specified review tool."
        }
        Some(McpPurchaseReviewAction::Confirm) => {
            "Confirm the pending purchases in a fresh review preview. This changes unsettled amounts. Require explicit user approval in the MCP client, then copy execution_arguments exactly (purchase IDs and revisions, or selection_fingerprint for a large batch)."
        }
        Some(McpPurchaseReviewAction::Reject) => {
            "Reject the pending purchases in a fresh review preview. Require explicit user approval in the MCP client, then copy execution_arguments exactly (purchase IDs and revisions, or selection_fingerprint for a large batch)."
        }
        Some(McpPurchaseReviewAction::Delete) => {
            "Remove pending, unposted purchases from the review queue without erasing their history. Require explicit user approval in the MCP client, then copy execution_arguments exactly (purchase IDs and revisions, or selection_fingerprint for a large batch)."
        }
        Some(McpPurchaseReviewAction::Reopen) => {
            "Return the exact purchases from a fresh reopen preview to pending. This can affect settlement. Require explicit user approval in the MCP client, then copy execution_arguments exactly."
        }
    };
    Some(build_tool(name, description, schema, action.is_none()))
}

fn build_tool(
    name: &'static str,
    description: &'static str,
    schema: Value,
    read_only: bool,
) -> Tool {
    Tool::new(
        name,
        description,
        Arc::new(
            schema
                .as_object()
                .expect("tool schema is an object")
                .clone(),
        ),
    )
    .with_annotations(
        ToolAnnotations::new()
            .read_only(read_only)
            .destructive(!read_only)
            .open_world(false),
    )
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{ "type": "oauth2", "scopes": [] }]),
    )])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReopenableInput {
    household_id: Uuid,
    cursor: Option<Uuid>,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetInput {
    purchase_id: String,
    revision: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewInput {
    household_id: Uuid,
    action: McpPurchaseReviewAction,
    purchases: Vec<TargetInput>,
    agent_display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecuteInput {
    household_id: Uuid,
    preview_id: Uuid,
    #[serde(default)]
    purchases: Vec<TargetInput>,
    selection_fingerprint: Option<String>,
    total_yen: i64,
    summary: String,
}

fn targets(rows: Vec<TargetInput>) -> Result<Vec<ReviewTarget>, ErrorData> {
    if rows.len() > MAX_REVIEW_PURCHASES {
        return Err(invalid_input());
    }
    rows.into_iter()
        .map(|row| {
            Ok(ReviewTarget {
                purchase_id: decode(&row.purchase_id, NodeKind::Purchase)
                    .or_else(|_| Uuid::parse_str(&row.purchase_id))
                    .map_err(|_| invalid_input())?,
                revision: row.revision,
            })
        })
        .collect::<Result<_, ErrorData>>()
}

fn actor(households: &[HouseholdContext], household_id: Uuid) -> Result<ReviewActor, ErrorData> {
    let household = households
        .iter()
        .find(|entry| entry.household_id == household_id)
        .ok_or_else(permission_required)?;
    Ok(ReviewActor {
        household_id,
        member_id: household.actor_id,
    })
}

fn publish_purchase_rows(mut response: Value) -> Value {
    if let Some(rows) = response.get_mut("purchases").and_then(Value::as_array_mut) {
        for row in rows {
            if let Some(id) = row
                .get("purchase_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                row["purchase_id"] = Value::String(encode(NodeKind::Purchase, id).to_string());
            }
        }
    }
    response
}

#[test]
fn exposed_review_rows_are_valid_inputs_to_the_same_review_tool() {
    let id = Uuid::from_u128(37);
    let exposed = publish_purchase_rows(json!({
        "purchases": [{"purchase_id": id, "revision": 1}]
    }));
    let rows = serde_json::from_value(exposed["purchases"].clone()).unwrap();
    assert_ne!(exposed["purchases"][0]["purchase_id"], id.to_string());
    assert_eq!(targets(rows).unwrap()[0].purchase_id, id);
}

pub(super) async fn run(
    pool: &PgPool,
    households: &[HouseholdContext],
    name: &str,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input = Value::Object(args.unwrap_or_default());
    if name == LIST {
        let form: ReopenableInput = serde_json::from_value(input).map_err(|_| invalid_input())?;
        let page = mcp_purchase_reviews::list_reopenable(
            pool,
            actor(households, form.household_id)?,
            form.cursor,
            form.limit.unwrap_or(INLINE_REVIEW_PURCHASES as u8),
        )
        .await
        .map_err(tool_error)?;
        return Ok(CallToolResult::structured(publish_purchase_rows(json!(
            page
        ))));
    }
    if name == PREVIEW {
        let form: PreviewInput = serde_json::from_value(input).map_err(|_| invalid_input())?;
        let request = PreviewRequest {
            actor: actor(households, form.household_id)?,
            action: form.action,
            purchases: targets(form.purchases)?,
            agent_display_name: form.agent_display_name,
        };
        let result = mcp_purchase_reviews::preview(pool, request)
            .await
            .map_err(tool_error)?;
        return Ok(CallToolResult::structured(json!({
            "operation": match form.action {
                McpPurchaseReviewAction::Confirm => CONFIRM,
                McpPurchaseReviewAction::Reject => REJECT,
                McpPurchaseReviewAction::Delete => DELETE,
                McpPurchaseReviewAction::Reopen => REOPEN,
            },
            "preview": publish_purchase_rows(result.tool_view()),
            "execution_arguments": publish_purchase_rows(result.execution_arguments(form.household_id)),
        })));
    }
    let action = match name {
        CONFIRM => McpPurchaseReviewAction::Confirm,
        REJECT => McpPurchaseReviewAction::Reject,
        DELETE => McpPurchaseReviewAction::Delete,
        REOPEN => McpPurchaseReviewAction::Reopen,
        _ => return Err(invalid_input()),
    };
    let form: ExecuteInput = serde_json::from_value(input).map_err(|_| invalid_input())?;
    let request = ExecuteRequest {
        actor: actor(households, form.household_id)?,
        action,
        preview_id: form.preview_id,
        selection_fingerprint: form.selection_fingerprint,
        purchases: targets(form.purchases)?,
        total_yen: form.total_yen,
        summary: form.summary,
    };
    // クライアントが表示する承認はMCPリクエストに含まれないため、サーバーでは権限と見積りの一致を検証する。
    let result = mcp_purchase_reviews::execute(pool, request)
        .await
        .map_err(tool_error)?;
    Ok(CallToolResult::structured(
        json!({"review": publish_purchase_rows(result.tool_view()), "applied": true}),
    ))
}

fn invalid_input() -> ErrorData {
    ErrorData::invalid_params(
        format!(
            "Invalid review arguments. A batch may include up to {MAX_REVIEW_PURCHASES} purchases and {MAX_REVIEW_ITEMS} items."
        ),
        None,
    )
}

fn permission_required() -> ErrorData {
    ErrorData::invalid_params("This user cannot review purchases in this household.", None)
}

fn tool_error(error: McpReviewError) -> ErrorData {
    use bookkeeping_application::purchase_mutations::ReviewPurchaseRejection;

    match error {
        McpReviewError::PermissionRequired => permission_required(),
        McpReviewError::InvalidInput => invalid_input(),
        McpReviewError::ConflictingPreview => ErrorData::invalid_params(
            "The preview expired, differs from the request, or the selected purchases or unsettled amounts changed. Request a new preview and ask for approval again.",
            None,
        ),
        McpReviewError::RequiresSmallerBatch => ErrorData::invalid_params(
            format!(
                "Use at most {INLINE_REVIEW_PURCHASES} purchases for reopening, rejection, deletion, or older purchases without a recorded payer."
            ),
            None,
        ),
        McpReviewError::TooManyPreviews => ErrorData::invalid_params(
            "Too many active review previews. Wait for the previous previews to expire.",
            None,
        ),
        McpReviewError::ReviewRejected(ReviewPurchaseRejection::UnknownPayment) => {
            ErrorData::invalid_params(
                "Identify the payer before confirming these purchases.",
                None,
            )
        }
        McpReviewError::ReviewRejected(ReviewPurchaseRejection::ClosedPeriod) => {
            ErrorData::invalid_params("The accounting period is closed.", None)
        }
        McpReviewError::ReviewRejected(_) => ErrorData::invalid_params(
            "Review the items, payment and allocations before confirming these purchases.",
            None,
        ),
        McpReviewError::Persistence => {
            ErrorData::internal_error("Purchase review could not be completed.", None)
        }
    }
}
