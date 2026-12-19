use std::sync::Arc;

use bookkeeping_domain::{
    ItemId, PurchaseId, Yen,
    purchase_commands::{
        CategoryId, CreatePurchaseCommand, CreatePurchaseItem, DatePrecision, PurchaseOccurredAt,
        PurchaseOrigin,
    },
    purchase_payer::PurchasePayer,
};
use chrono::{FixedOffset, NaiveDate, TimeZone, Utc};
use cross_context_postgres::create_purchase_workflow::{
    McpPendingPurchase, McpPurchaseConfidence, McpPurchaseError, McpPurchaseRequestError,
    RecordedItemAllocation, SimplePurchaseDetails, create_mcp_pending_purchase,
};
use horse_graphql_api::node_id::{decode_category_id, decode_member_id};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor};

const NAME: &str = "create_purchase";
const LEGACY_NAME: &str = "create_purchase_draft";

pub(super) fn contains(name: &str) -> bool {
    matches!(name, NAME | LEGACY_NAME)
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    [NAME, LEGACY_NAME].into_iter().map(tool)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingInput {
    household_id: Uuid,
    occurred_on: String,
    merchant: String,
    items: Vec<PendingItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording: Option<Recording>,
    document_id: Uuid,
    source_reference: String,
    rationale: String,
    confidence: Confidence,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_display_name: Option<String>,
    idempotency_key: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingItem {
    name: String,
    amount_yen: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    category_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    member_allocations: Vec<MemberWeight>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ExplicitPayer {
    Member { member_id: String },
    Shared,
    Unknown,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MemberWeight {
    member_id: String,
    weight: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    payer: Option<ExplicitPayer>,
    payment_identifier: Option<String>,
    #[serde(default)]
    member_allocations: Vec<MemberWeight>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Confidence {
    Low,
    Medium,
    High,
}

fn tool(name: &'static str) -> Tool {
    let allocations_schema = json!({
        "type": "array", "maxItems": 100,
        "items": {
            "type": "object", "additionalProperties": false,
            "required": ["member_id", "weight"],
            "properties": {
                "member_id": {"type": "string", "description": "Member ID as returned by get_household_context."},
                "weight": {"type": "integer", "minimum": 1, "maximum": 2147483647}
            }
        }
    });
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["household_id", "occurred_on", "merchant", "items", "document_id",
                     "source_reference", "rationale", "confidence", "idempotency_key"],
        "properties": {
            "household_id": {"type": "string", "format": "uuid"},
            "occurred_on": {"type": "string", "format": "date"},
            "merchant": {"type": "string", "maxLength": 240},
            "recording": {
                "type": "object", "additionalProperties": false,
                "properties": {
                    "payer": {
                        "oneOf": [
                            {"type": "object", "additionalProperties": false, "required": ["kind", "member_id"],
                             "properties": {"kind": {"const": "member"}, "member_id": {"type": "string", "description": "Member ID as returned by get_household_context."}}},
                            {"type": "object", "additionalProperties": false, "required": ["kind"],
                             "properties": {"kind": {"enum": ["shared", "unknown"]}}}
                        ]
                    },
                    "payment_identifier": {"type": "string", "maxLength": 120,
                        "description": "Optional saved label used only when no payer was provided. No match means unknown."},
                    "member_allocations": allocations_schema
                }
            },
            "items": {
                "type": "array", "minItems": 1, "maxItems": 100,
                "items": {
                    "type": "object", "additionalProperties": false,
                    "required": ["name", "amount_yen"],
                    "properties": {
                        "name": {"type": "string", "minLength": 1},
                        "amount_yen": {"type": "integer", "minimum": -bookkeeping_domain::MAX_YEN, "maximum": bookkeeping_domain::MAX_YEN, "description": "Signed yen. A negative amount is a discount or refund and requires recording."},
                        "category_id": {"type": "string", "description": "Category ID as returned by get_household_context."},
                        "member_allocations": allocations_schema
                    }
                }
            },
            "document_id": {"type": "string", "format": "uuid"},
            "source_reference": {"type": "string", "minLength": 1, "maxLength": 256},
            "rationale": {"type": "string", "minLength": 1, "maxLength": 2000},
            "confidence": {"type": "string", "enum": ["low", "medium", "high"]},
            "agent_display_name": {"type": "string", "minLength": 1, "maxLength": 120,
                "description": "Optional, unverified label for the registering agent. Never determines the authorized user."},
            "idempotency_key": {"type": "string", "minLength": 1, "maxLength": 200}
        }
    })
    .as_object()
    .cloned()
    .expect("MCP purchase schema is an object");
    Tool::new(
        name,
        "Create a purchase awaiting human review using an existing household document. Call find_duplicate_candidates before creating a new draft. This tool does not post a purchase or register a document.",
        Arc::new(schema),
    )
    .with_annotations(ToolAnnotations::new().read_only(false).destructive(false).idempotent(true).open_world(false))
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{ "type": "oauth2", "scopes": [] }]),
    )])))
}

pub(super) async fn execute(
    pool: &PgPool,
    caller: &VerifiedMcpActor,
    households: &[HouseholdContext],
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input: PendingInput =
        serde_json::from_value(Value::Object(args.unwrap_or_default())).map_err(|_| bad_input())?;
    let actor_id = households
        .iter()
        .find(|entry| entry.household_id == input.household_id)
        .map(|entry| entry.actor_id)
        .ok_or_else(unavailable)?;
    let request = command(caller, actor_id, input)?;
    let result = create_mcp_pending_purchase(pool, actor_id, &caller.0, request)
        .await
        .map_err(|error| match error {
            McpPurchaseError::Forbidden => unavailable(),
            McpPurchaseError::InvalidEvidence => ErrorData::invalid_params(
                "A document in this household and a source reference and rationale are required.",
                None,
            ),
            McpPurchaseError::RecordingInvalid => bad_input(),
            McpPurchaseError::RecordingConflict => ErrorData::invalid_params(
                "This accounting period is closed, or the idempotency key was used for different arguments.",
                None,
            ),
            error @ McpPurchaseError::Workflow(_) => workflow_error(&error),
            McpPurchaseError::Pool | McpPurchaseError::Database(_) => {
                ErrorData::internal_error("Purchase draft could not be saved.", None)
            }
        })?;
    Ok(CallToolResult::structured(json!({
        "purchase_id": result.purchase_id,
        "created": result.created,
    })))
}

fn command(
    caller: &VerifiedMcpActor,
    actor_id: Uuid,
    input: PendingInput,
) -> Result<McpPendingPurchase, ErrorData> {
    if input.household_id.is_nil()
        || input.document_id.is_nil()
        || !(1..=100).contains(&input.items.len())
        || !(1..=200).contains(&input.idempotency_key.len())
        || input.idempotency_key.trim() != input.idempotency_key
        || input.idempotency_key.chars().any(char::is_control)
        || input.agent_display_name.as_ref().is_some_and(|name| {
            name.is_empty()
                || name.len() > 120
                || name.trim() != name
                || name.chars().any(char::is_control)
        })
    {
        return Err(bad_input());
    }
    let date =
        NaiveDate::parse_from_str(&input.occurred_on, "%Y-%m-%d").map_err(|_| bad_input())?;
    if date.format("%Y-%m-%d").to_string() != input.occurred_on || input.occurred_on.len() != 10 {
        return Err(bad_input());
    }
    let tokyo = FixedOffset::east_opt(9 * 60 * 60).expect("valid Tokyo offset");
    let occurred_at = tokyo
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"))
        .single()
        .ok_or_else(bad_input)?
        .with_timezone(&Utc);

    // 再送のたびに生成するIDを含めると同じ入力でも照合に失敗するため、認証済みの利用者と入力だけをハッシュする。
    let fingerprint = Sha256::digest(
        serde_json::to_vec(&(&caller.0, actor_id, &input)).map_err(|_| bad_input())?,
    )
    .into();
    if input.recording.is_none()
        && input
            .items
            .iter()
            .any(|item| !item.member_allocations.is_empty())
    {
        return Err(bad_input());
    }
    let recording = input
        .recording
        .map(|recording| {
            let payer = match recording.payer {
                Some(ExplicitPayer::Member { member_id }) => Some(PurchasePayer::Member(
                    member_uuid(&member_id).ok_or_else(bad_input)?,
                )),
                Some(ExplicitPayer::Shared) => Some(PurchasePayer::Shared),
                Some(ExplicitPayer::Unknown) => Some(PurchasePayer::Unknown),
                None => None,
            };
            Ok(SimplePurchaseDetails {
                payer,
                payment_identifier: recording.payment_identifier,
                allocations: member_weights(&recording.member_allocations)?,
                item_allocations: input
                    .items
                    .iter()
                    .map(|item| {
                        Ok(RecordedItemAllocation {
                            amount: bookkeeping_domain::RecordedYen::new(item.amount_yen)
                                .map_err(|_| bad_input())?,
                            weights: member_weights(&item.member_allocations)?,
                        })
                    })
                    .collect::<Result<_, ErrorData>>()?,
            })
        })
        .transpose()?;
    let items = input
        .items
        .into_iter()
        .map(|item| {
            Ok(CreatePurchaseItem {
                item_id: ItemId::new(Uuid::now_v7().to_string()).map_err(|_| bad_input())?,
                name: item.name,
                amount_yen: if recording.is_some() {
                    bookkeeping_domain::RecordedYen::new(item.amount_yen)
                        .map_err(|_| bad_input())?
                        .magnitude()
                } else {
                    Yen::new(item.amount_yen).map_err(|_| bad_input())?
                },
                category_id: item
                    .category_id
                    .as_deref()
                    .map(|value| {
                        decode_category_id(value)
                            .or_else(|| Uuid::parse_str(value).ok())
                            .map(CategoryId::new)
                            .ok_or_else(bad_input)
                    })
                    .transpose()?,
                product_variant_id: None,
                quantity: None,
                printed_unit_price: None,
                requested_allocations: Vec::new(),
            })
        })
        .collect::<Result<_, ErrorData>>()?;
    Ok(McpPendingPurchase {
        household_id: input.household_id,
        recording,
        document_id: input.document_id,
        source_reference: input.source_reference,
        rationale: input.rationale,
        agent_display_name: input.agent_display_name,
        confidence: match input.confidence {
            Confidence::Low => McpPurchaseConfidence::Low,
            Confidence::Medium => McpPurchaseConfidence::Medium,
            Confidence::High => McpPurchaseConfidence::High,
        },
        idempotency_key: input.idempotency_key,
        request_fingerprint: fingerprint,
        purchase: CreatePurchaseCommand {
            purchase_id: PurchaseId::new(Uuid::now_v7().to_string()).map_err(|_| bad_input())?,
            occurred_at: PurchaseOccurredAt::new(occurred_at),
            date_precision: DatePrecision::DateOnly,
            merchant: input.merchant,
            origin: PurchaseOrigin::AiAssisted,
            source_document_id: None,
            source_reference: None,
            receipt_candidate_id: None,
            manual_amount_override_reason: None,
            items,
            payments: Vec::new(),
        },
    })
}

fn member_uuid(value: &str) -> Option<Uuid> {
    decode_member_id(value).or_else(|| Uuid::parse_str(value).ok())
}

fn member_weights(rows: &[MemberWeight]) -> Result<Vec<(Uuid, i32)>, ErrorData> {
    rows.iter()
        .map(|row| {
            let member = member_uuid(&row.member_id).ok_or_else(bad_input)?;
            Ok((member, row.weight))
        })
        .collect()
}

fn workflow_error(error: &McpPurchaseError) -> ErrorData {
    match error.request_error() {
        Some(McpPurchaseRequestError::InvalidPurchase) => bad_input(),
        Some(McpPurchaseRequestError::IdempotencyConflict) => ErrorData::invalid_params(
            "This idempotency key was already used for different arguments.",
            None,
        ),
        Some(McpPurchaseRequestError::ClosedPeriod) => {
            ErrorData::invalid_params("The accounting period is closed.", None)
        }
        None => ErrorData::internal_error("Purchase draft could not be saved.", None),
    }
}

fn unavailable() -> ErrorData {
    ErrorData::invalid_params(
        "This user cannot create a draft for the selected household.",
        None,
    )
}

fn bad_input() -> ErrorData {
    ErrorData::invalid_params(
        "Arguments do not match the purchase draft input schema.",
        None,
    )
}
