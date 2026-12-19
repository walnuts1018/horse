use std::sync::Arc;

use bookkeeping_domain::{
    ItemId, PurchaseId, RecordedYen,
    purchase_commands::{
        CategoryId, CreatePurchaseCommand, CreatePurchaseItem, PurchaseOccurredAt, PurchaseOrigin,
    },
    purchase_payer::PurchasePayer,
};
use cross_context_postgres::create_purchase_workflow::{
    McpPendingPurchase, McpPurchaseConfidence, McpPurchaseError, McpPurchaseEvidence,
    McpPurchaseRequestError, RecordedItemAllocation, SimplePurchaseDetails,
    create_mcp_pending_purchase,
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

use super::{
    HouseholdContext, VerifiedMcpActor,
    purchase_values::{
        PurchaseMeasureInput, PurchaseUnitPriceInput, measure_schema, purchase_time,
        unit_price_schema,
    },
};

const NAME: &str = "create_purchase";
const LEGACY_NAME: &str = "create_purchase_draft";

pub(super) fn valid_purchase_registration_key(key: &str) -> bool {
    (1..=200).contains(&key.len()) && key.trim() == key && !key.chars().any(char::is_control)
}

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
    #[serde(skip_serializing_if = "Option::is_none")]
    occurred_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    occurred_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    merchant: Option<String>,
    items: Vec<PendingItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording: Option<Recording>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rationale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confidence: Option<Confidence>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    quantity: Option<PurchaseMeasureInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    printed_unit_price: Option<PurchaseUnitPriceInput>,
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
        "required": ["household_id", "items", "idempotency_key"],
        "oneOf": [{"required": ["occurred_on"]}, {"required": ["occurred_at"]}],
        "properties": {
            "household_id": {"type": "string", "format": "uuid"},
            "occurred_on": {"type": "string", "format": "date", "description": "Date in Japan when the time is not known."},
            "occurred_at": {"type": "string", "format": "date-time", "description": "Exact transaction time with its UTC offset, if known. Do not provide occurred_on as well."},
            "merchant": {"type": "string", "maxLength": 240, "description": "Omit when unknown; do not invent a merchant."},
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
                        "description": "Optional saved label used only when no payer was provided. Include document_id so the lookup result can be recorded with the attachment. No match means unknown."},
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
                        "amount_yen": {"type": "integer", "minimum": -bookkeeping_domain::MAX_YEN, "maximum": bookkeeping_domain::MAX_YEN, "description": "Final payable amount in signed yen. Use a negative amount for a discount or refund. The server does not calculate tax or multiply the quantity by the printed price."},
                        "category_id": {"type": "string", "description": "Category ID as returned by get_household_context."},
                        "quantity": measure_schema(),
                        "printed_unit_price": unit_price_schema(),
                        "member_allocations": allocations_schema
                    }
                }
            },
            "document_id": {"type": "string", "format": "uuid", "description": "Optional document_id returned by receipt upload or register_evidence. It must belong to this household."},
            "source_reference": {"type": "string", "minLength": 1, "maxLength": 256},
            "rationale": {"type": "string", "minLength": 1, "maxLength": 2000},
            "confidence": {"type": "string", "enum": ["low", "medium", "high"]},
            "agent_display_name": {"type": "string", "minLength": 1, "maxLength": 120,
                "description": "Optional, unverified label for the registering agent, recorded with document_id. Never determines the authorized user."},
            "idempotency_key": {"type": "string", "minLength": 1, "maxLength": 200,
                "description": "Stable key for this purchase. After an ambiguous failure, use get_purchase with this key or resend the same arguments with this key. Never split or use a new key for this purchase."}
        }
    })
    .as_object()
    .cloned()
    .expect("MCP purchase schema is an object");
    Tool::new(
        name,
        if name == LEGACY_NAME {
            "Deprecated alias for create_purchase. Same inputs and result; creates an unconfirmed purchase."
        } else {
            "Create a purchase awaiting human review. Check find_duplicate_candidates first. Attach a document_id returned by receipt upload or register_evidence when available; no attachment is required. This tool never confirms the purchase."
        },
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
                "If supplied, document_id must refer to an attachment in this household. Source details and payment-identifier inference require document_id.",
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
        "purchase_id": published_purchase_id(&result.purchase_id)?,
        "created": result.created,
    })))
}

fn published_purchase_id(value: &str) -> Result<String, ErrorData> {
    use horse_graphql_api::node_id::{NodeKind, encode};

    let id = Uuid::parse_str(value)
        .map_err(|_| ErrorData::internal_error("Stored purchase ID is invalid.", None))?;
    Ok(encode(NodeKind::Purchase, id).to_string())
}

#[test]
fn purchase_receipt_uses_the_relay_purchase_node_id() {
    use horse_graphql_api::node_id::{NodeKind, decode};

    let id = Uuid::from_u128(37);
    let receipt_id = published_purchase_id(&id.to_string()).unwrap();
    assert_ne!(receipt_id, id.to_string());
    assert_eq!(decode(&receipt_id, NodeKind::Purchase), Ok(id));
    assert!(decode(&receipt_id, NodeKind::Member).is_err());
    assert!(published_purchase_id("not-a-purchase").is_err());
}

fn command(
    caller: &VerifiedMcpActor,
    actor_id: Uuid,
    input: PendingInput,
) -> Result<McpPendingPurchase, ErrorData> {
    if input.household_id.is_nil()
        || input.document_id.is_some_and(|id| id.is_nil())
        || !(1..=100).contains(&input.items.len())
        || !valid_purchase_registration_key(&input.idempotency_key)
        || input.agent_display_name.as_ref().is_some_and(|name| {
            name.is_empty()
                || name.len() > 120
                || name.trim() != name
                || name.chars().any(char::is_control)
        })
    {
        return Err(bad_input());
    }
    let (occurred_at, date_precision) =
        purchase_time(input.occurred_on.as_deref(), input.occurred_at.as_deref())
            .ok_or_else(bad_input)?;
    if input.document_id.is_none()
        && (input.source_reference.is_some()
            || input.rationale.is_some()
            || input.confidence.is_some()
            || input.agent_display_name.is_some()
            || input.recording.as_ref().is_some_and(|recording| {
                recording.payer.is_none() && recording.payment_identifier.is_some()
            }))
    {
        return Err(ErrorData::invalid_params(
            "Set document_id when supplying source details or using payment-identifier inference.",
            None,
        ));
    }

    // 再送のたびに生成するIDを含めると同じ入力でも照合に失敗するため、認証済みの利用者と入力だけをハッシュする。
    let fingerprint = Sha256::digest(
        serde_json::to_vec(&(&caller.0, actor_id, &input)).map_err(|_| bad_input())?,
    )
    .into();
    let Recording {
        payer,
        payment_identifier,
        member_allocations,
    } = input.recording.unwrap_or(Recording {
        payer: None,
        payment_identifier: None,
        member_allocations: Vec::new(),
    });
    let payer = match payer {
        Some(ExplicitPayer::Member { member_id }) => Some(PurchasePayer::Member(
            member_uuid(&member_id).ok_or_else(bad_input)?,
        )),
        Some(ExplicitPayer::Shared) => Some(PurchasePayer::Shared),
        Some(ExplicitPayer::Unknown) => Some(PurchasePayer::Unknown),
        None => None,
    };
    let recording = SimplePurchaseDetails {
        payer,
        payment_identifier,
        allocations: member_weights(&member_allocations)?,
        item_allocations: input
            .items
            .iter()
            .map(|item| {
                Ok(RecordedItemAllocation {
                    amount: RecordedYen::new(item.amount_yen).map_err(|_| bad_input())?,
                    weights: member_weights(&item.member_allocations)?,
                })
            })
            .collect::<Result<_, ErrorData>>()?,
    };
    let items = input
        .items
        .into_iter()
        .map(|item| {
            Ok(CreatePurchaseItem {
                item_id: ItemId::new(Uuid::now_v7().to_string()).map_err(|_| bad_input())?,
                name: item.name,
                amount_yen: RecordedYen::new(item.amount_yen)
                    .map_err(|_| bad_input())?
                    .magnitude(),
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
                quantity: item
                    .quantity
                    .map(|value| value.measure().ok_or_else(bad_input))
                    .transpose()?,
                printed_unit_price: item
                    .printed_unit_price
                    .map(|value| value.price().ok_or_else(bad_input))
                    .transpose()?,
                requested_allocations: Vec::new(),
            })
        })
        .collect::<Result<_, ErrorData>>()?;
    Ok(McpPendingPurchase {
        household_id: input.household_id,
        recording: Some(recording),
        evidence: input.document_id.map(|document_id| McpPurchaseEvidence {
            document_id,
            source_reference: input.source_reference,
            rationale: input.rationale,
            agent_display_name: input.agent_display_name,
            confidence: input.confidence.map(|confidence| match confidence {
                Confidence::Low => McpPurchaseConfidence::Low,
                Confidence::Medium => McpPurchaseConfidence::Medium,
                Confidence::High => McpPurchaseConfidence::High,
            }),
        }),
        idempotency_key: input.idempotency_key,
        request_fingerprint: fingerprint,
        purchase: CreatePurchaseCommand {
            purchase_id: PurchaseId::new(Uuid::now_v7().to_string()).map_err(|_| bad_input())?,
            occurred_at: PurchaseOccurredAt::new(occurred_at),
            date_precision,
            merchant: input.merchant.unwrap_or_default(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use bookkeeping_domain::purchase_commands::DatePrecision;

    const HOUSEHOLD: &str = "01933452-0b05-7613-96d8-7ab289000003";
    const DOCUMENT: &str = "01933452-0b05-7613-96d8-7ab289000004";

    fn parse(payload: Value) -> Result<McpPendingPurchase, ErrorData> {
        let caller = VerifiedMcpActor("test-actor".into());
        command(
            &caller,
            Uuid::from_u128(9),
            serde_json::from_value(payload).map_err(|_| bad_input())?,
        )
    }

    #[test]
    fn no_evidence_shop_or_time_is_required_to_record_known_purchase_data() {
        let command = parse(json!({
            "household_id": HOUSEHOLD,
            "occurred_on": "2026-12-19",
            "items": [
                {"name": "りんご", "amount_yen": 480, "quantity": {"numerator": 3, "denominator": 1, "unit":"個"},
                 "printed_unit_price": {"amount_yen": 160, "basis": {"numerator":1, "denominator":1, "unit":"個"}}},
                {"name": "値引き", "amount_yen": -30}
            ],
            "idempotency_key": "fixture",
        })).unwrap();
        assert!(command.evidence.is_none());
        assert!(command.purchase.merchant.is_empty());
        assert_eq!(command.purchase.date_precision, DatePrecision::DateOnly);
        assert_eq!(command.purchase.items[0].quantity.unwrap().numerator(), 3);
        assert_eq!(
            command.purchase.items[0]
                .printed_unit_price
                .as_ref()
                .unwrap()
                .amount_yen
                .value(),
            160
        );
        assert_eq!(
            command.recording.unwrap().item_allocations[1]
                .amount
                .value(),
            -30
        );
    }

    #[test]
    fn document_registration_id_and_exact_time_pass_through_without_inventing_source_details() {
        let mut request = json!({
            "household_id": HOUSEHOLD,
            "occurred_at": "2026-12-19T08:12:04+09:00",
            "document_id": DOCUMENT,
            "items": [{"name":"Item", "amount_yen":500}],
            "idempotency_key":"fixture",
        });
        let command = parse(request.clone()).unwrap();
        assert_eq!(command.evidence.unwrap().document_id.to_string(), DOCUMENT);
        assert_eq!(command.purchase.date_precision, DatePrecision::DateTime);
        assert_eq!(
            command.purchase.occurred_at.value().to_rfc3339(),
            "2026-12-18T23:12:04+00:00"
        );
        request["occurred_on"] = json!("2026-12-19");
        assert!(parse(request).is_err());
    }

    #[test]
    fn old_payload_fingerprint_is_unchanged_for_safe_retries() {
        let input = format!(
            r#"{{"household_id":"{HOUSEHOLD}","occurred_on":"2026-12-19","merchant":"Shop","items":[{{"name":"Item","amount_yen":500}}],"document_id":"{DOCUMENT}","source_reference":"receipt","rationale":"Known","confidence":"high","idempotency_key":"fixture"}}"#
        );
        let command = parse(serde_json::from_str(&input).unwrap()).unwrap();
        let mut digest = Sha256::new();
        digest.update(format!(
            r#"["test-actor","{}",{input}]"#,
            Uuid::from_u128(9)
        ));
        assert_eq!(
            command.request_fingerprint,
            <[u8; 32]>::from(digest.finalize())
        );
    }
}

#[cfg(test)]
#[path = "mcp_purchase_id_db_test.rs"]
mod purchase_id_db_test;
