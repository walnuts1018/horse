use std::{collections::BTreeSet, sync::Arc};

use async_graphql::{Request, Variables};
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use bookkeeping_domain::purchase_payer::PurchasePayer;
use cross_context_postgres::{
    mcp_purchase_correction_proposals::{
        BatchProposal, BatchProposalError, CorrectionProposalError, CorrectionProposalInput,
        MAX_BATCH_PROPOSALS, ProposalActor, find_batch, record, record_batch,
    },
    purchase_command_result::{
        PurchaseCommandResult, PurchaseCommandResultError, load_purchase_command_result,
    },
    purchase_correction_approvals::CorrectionBlock,
    selective_purchase_correction::ItemMetadataPatch,
};
use horse_graphql_api::{
    Actor, Schema, encode_household_id,
    node_id::{NodeKind, decode, encode},
};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    HouseholdContext,
    purchase_values::{
        PurchaseMeasureInput, PurchaseUnitPriceInput, graphql_measure, measure_schema,
        purchase_time, tokyo, unit_price_schema,
    },
};

use crate::{ApiState, SessionPrincipal, require_household_member, with_no_store};

pub(super) const NAME: &str = "update_purchase";
pub(super) const BATCH_NAME: &str = "propose_purchase_corrections";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Intent {
    EditPending,
    ProposeCorrection,
    ProposeCancellation,
    ProposeItemCancellation,
    ProposeItemMetadata,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Payer {
    Member { member_id: String },
    Shared,
    Unknown,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberWeight {
    member_id: String,
    weight: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    item_id: Option<String>,
    name: String,
    amount_yen: i64,
    category_id: Option<String>,
    #[serde(default, deserialize_with = "optional_value")]
    quantity: Option<Option<PurchaseMeasureInput>>,
    #[serde(default, deserialize_with = "optional_value")]
    printed_unit_price: Option<Option<PurchaseUnitPriceInput>>,
    #[serde(default, deserialize_with = "present_value")]
    member_allocations: Option<Vec<MemberWeight>>,
}

fn optional_value<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    household_id: Uuid,
    purchase_id: String,
    expected_revision: i32,
    intent: Intent,
    cancel_item_id: Option<String>,
    item_metadata: Option<Vec<ItemMetadata>>,
    occurred_on: Option<String>,
    occurred_at: Option<String>,
    merchant: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    payer: Option<Payer>,
    #[serde(default)]
    time_only: bool,
    #[serde(default)]
    burden_only: bool,
    #[serde(default)]
    effective_adjustment: bool,
    replacement_total_yen: Option<i64>,
    #[serde(default, deserialize_with = "present_value")]
    member_allocations: Option<Vec<MemberWeight>>,
    items: Option<Vec<Item>>,
    reason: Option<String>,
    idempotency_key: String,
}

fn present_value<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemMetadata {
    item_id: String,
    name: Option<String>,
    #[serde(default, deserialize_with = "optional_value")]
    category_id: Option<Option<String>>,
}

fn update_schema() -> Value {
    let weights = json!({"type":"array","maxItems":100,"items":{
        "type":"object","additionalProperties":false,"required":["member_id","weight"],
        "properties":{"member_id":{"type":"string"},"weight":{"type":"integer","minimum":1,"maximum":2147483647}}
    }});
    let mut purchase_weights = weights.clone();
    purchase_weights["description"] = json!(
        "For a full edit, omit to keep the purchase default, supply weights to replace it, or supply [] to use the household default on the purchase date."
    );
    let mut item_weights = weights;
    item_weights["description"] = json!(
        "For an existing item, omit to keep its saved weights. For a new item, or an explicit [], use the purchase default. If that default includes a former household member, specify current members' weights instead."
    );
    json!({
        "type":"object","additionalProperties":false,
        "required":["household_id","purchase_id","expected_revision","intent","idempotency_key"],
        "allOf":correction_constraints(true),
        "not":{"required":["occurred_on","occurred_at"]},
        "properties":{
            "household_id":{"type":"string","format":"uuid"},
            "purchase_id":{"type":"string"},
            "expected_revision":{"type":"integer","minimum":1,"maximum":2147483646},
            "intent":{"enum":["edit_pending","propose_correction","propose_cancellation","propose_item_cancellation","propose_item_metadata"]},
            "item_metadata":{"type":"array","minItems":1,"maxItems":100,
                "description":"For propose_item_metadata, change item names or categories without changing amounts or allocations. Use null to clear a category.",
                "items":{"type":"object","additionalProperties":false,"required":["item_id"],
                    "anyOf":[{"required":["name"]},{"required":["category_id"]}],
                    "properties":{"item_id":{"type":"string"},"name":{"type":"string","minLength":1,"maxLength":240},
                        "category_id":{"type":["string","null"]}}}},
            "cancel_item_id":{"type":"string","description":"The confirmed purchase item ID to cancel. Only for propose_item_cancellation."},
            "occurred_on":{"type":"string","format":"date","description":"Local date in Japan. With time_only, records a date without a time. Otherwise, the recorded time is kept when the date is unchanged."},
            "occurred_at":{"type":"string","format":"date-time","description":"Exact new transaction time with its UTC offset."},
            "merchant":{"type":"string","maxLength":240,"description":"Omit to preserve the recorded merchant. Use an empty string to clear it."},
            "time_only":{"type":"boolean","description":"For a confirmed purchase, propose changing only the date or timestamp. If the purchase has accounting adjustments, the Tokyo date must stay the same. Omit payer and items."},
            "burden_only":{"type":"boolean","description":"Propose changing the effective burden of a confirmed purchase. Supply member_allocations and reason, and omit all other replacement fields."},
            "effective_adjustment":{"type":"boolean","description":"Propose an adjustment to a confirmed purchase without replacing its items, including a purchase with existing adjustments. Supply reason and one or more of replacement_total_yen, a known payer, or member_allocations. Omitted values retain the effective current total, payer, and proportions."},
            "replacement_total_yen":{"type":"integer","minimum": -bookkeeping_domain::MAX_YEN,"maximum":bookkeeping_domain::MAX_YEN,"description":"With effective_adjustment only, the desired effective total in signed JPY, not the difference or the original item sum."},
            "payer":{"description":"Omit to keep the saved payer. To clear it, use kind unknown.","oneOf":[
                {"type":"object","required":["kind","member_id"],"additionalProperties":false,
                 "properties":{"kind":{"const":"member"},"member_id":{"type":"string"}}},
                {"type":"object","required":["kind"],"additionalProperties":false,
                 "properties":{"kind":{"enum":["shared","unknown"]}}}
            ]},
            "member_allocations": purchase_weights,
            "items":{"type":"array","minItems":1,"maxItems":100,"items":{
                "type":"object","additionalProperties":false,"required":["name","amount_yen"],
                "properties":{"item_id":{"type":"string"},"name":{"type":"string","maxLength":240},
                    "amount_yen":{"type":"integer"},"category_id":{"type":"string"},
                    "quantity":measure_schema(),"printed_unit_price":unit_price_schema(),
                    "member_allocations":item_weights}
            }},
            "reason":{"type":"string","maxLength":2000,"description":"Required when proposing a correction or cancellation of a confirmed purchase."},
            "idempotency_key":{"type":"string","minLength":1,"maxLength":200}
        }
    })
}

fn correction_constraints(single: bool) -> Value {
    let mut timestamp = json!({
        "required":["reason"],
        "oneOf":[{"required":["occurred_on"]},{"required":["occurred_at"]}],
        "not":{"anyOf":[{"required":["merchant"]},{"required":["payer"]},
                         {"required":["items"]},{"required":["member_allocations"]}]}
    });
    let mut burden = json!({
        "required":["member_allocations","reason"],
        "properties":{"member_allocations":{"minItems":1},"reason":{"maxLength":500}},
        "not":{"anyOf":[{"required":["occurred_on"]},{"required":["occurred_at"]},
                         {"required":["merchant"]},{"required":["payer"]},{"required":["items"]}]}
    });
    timestamp["properties"] = json!({"burden_only":{"const":false}});
    burden["properties"]["time_only"] = json!({"const":false});
    if single {
        timestamp["properties"]["intent"] = json!({"const":"propose_correction"});
        burden["properties"]["intent"] = json!({"const":"propose_correction"});
    }
    let time_mode = json!({"required":["time_only"],"properties":{"time_only":{"const":true}}});
    let burden_mode =
        json!({"required":["burden_only"],"properties":{"burden_only":{"const":true}}});
    let mut special_modes = vec![time_mode.clone(), burden_mode.clone()];
    let adjustment_mode = json!({"required":["effective_adjustment"],"properties":{"effective_adjustment":{"const":true}}});
    let mut adjustment = json!({
        "required":["reason"],
        "anyOf":[{"required":["replacement_total_yen"]},{"required":["payer"]},
                 {"required":["member_allocations"],"properties":{"member_allocations":{"minItems":1}}}],
        "properties":{"time_only":{"const":false},"burden_only":{"const":false},"reason":{"maxLength":500}},
        "not":{"anyOf":[{"required":["occurred_on"]},{"required":["occurred_at"]},
                         {"required":["merchant"]},{"required":["items"]}]}
    });
    if single {
        adjustment["properties"]["intent"] = json!({"const":"propose_correction"});
    }
    special_modes.push(adjustment_mode.clone());
    let mut constraints = vec![
        json!({"if":time_mode,"then":timestamp}),
        json!({"if":burden_mode,"then":burden}),
        json!({"if":adjustment_mode,"then":adjustment,
               "else":{"not":{"required":["replacement_total_yen"]}}}),
    ];
    let item_metadata = if single {
        json!({"properties":{"intent":{"const":"propose_item_metadata"}}})
    } else {
        json!({"required":["item_metadata"]})
    };
    special_modes.push(item_metadata.clone());
    constraints.push(json!({
        "if":item_metadata,
        "then":{
            "required":["reason","item_metadata"],
            "properties":{"reason":{"maxLength":500}},
            "not":{"anyOf":[{"required":["occurred_on"]},{"required":["occurred_at"]},
                {"required":["merchant"]},{"required":["payer"]},{"required":["items"]},
                {"required":["member_allocations"]},{"required":["time_only"]},
                {"required":["burden_only"]},{"required":["effective_adjustment"]},
                {"required":["cancel_item_id"]}]}
        },
        "else":{"not":{"required":["item_metadata"]}}
    }));
    if single {
        let cancellation =
            json!({"required":["intent"],"properties":{"intent":{"const":"propose_cancellation"}}});
        let item_cancellation =
            json!({"properties":{"intent":{"const":"propose_item_cancellation"}}});
        special_modes.push(item_cancellation.clone());
        constraints.push(json!({
            "if":item_cancellation,
            "then":{
                "required":["reason","cancel_item_id"],
                "properties":{"reason":{"maxLength":500}},
                "not":{"anyOf":[{"required":["occurred_on"]},{"required":["occurred_at"]},
                    {"required":["merchant"]},{"required":["payer"]},{"required":["items"]},
                    {"required":["member_allocations"]},{"required":["time_only"]},
                    {"required":["burden_only"]},{"required":["effective_adjustment"]}]}
            },
            "else":{"not":{"required":["cancel_item_id"]}}
        }));
        special_modes.push(cancellation.clone());
        constraints.push(json!({
            "if":cancellation,
            "then":{
                "required":["reason"],
                "not":{"anyOf":[{"required":["occurred_on"]},{"required":["occurred_at"]},
                                 {"required":["merchant"]},{"required":["payer"]},{"required":["items"]},
                                 {"required":["member_allocations"]},{"required":["time_only"]},
                                 {"required":["burden_only"]}]}
            }
        }));
    }
    constraints.push(json!({
        "if":{"not":{"anyOf":special_modes}},
        "then":{"required":["items"]}
    }));
    Value::Array(constraints)
}

pub(super) fn tool() -> Tool {
    let schema = update_schema();
    Tool::new(NAME, "Replace the submitted fields of a pending purchase without confirming it, or separately record a proposed replacement for a confirmed purchase. A proposal never changes the recorded purchase or settlement. For a replacement, preserve item IDs and supply all items. For a date or timestamp correction, set time_only to true and supply a reason and exactly one of occurred_on or occurred_at. Omit payer and items. Both dates must be in open accounting periods. Adjusted purchases can change time only on their current Tokyo date. For an effective burden correction, set burden_only to true and supply only member_allocations and reason. The amount, payer, item allocations, and adjustment history are preserved. Set effective_adjustment to true to propose a new amount, known payer, or burden using the same adjustment logic as the Web ledger. Omit dates, merchant and items; this does not change the original purchase or delete earlier adjustments. For confirmed purchase cancellation, use intent propose_cancellation with reason and the current purchase revision; omit all edit fields. Use propose_item_cancellation with cancel_item_id, reason and the current purchase revision to remove one item from totals, keeping the original receipt and line in history. Cancelling a negative item increases the total. Items already cancelled and purchases with a whole-purchase adjustment are ineligible. Use propose_item_metadata to correct names or categories on active items, even after other items have been cancelled. After a whole-purchase adjustment only names can be corrected. Preview and explicitly approve the cancellation using the correction proposal tools.",
        Arc::new(schema.as_object().expect("schema is an object").clone()))
        .with_annotations(ToolAnnotations::new().read_only(false).destructive(true).idempotent(true).open_world(false))
        .with_meta(MetaObject(Map::from_iter([("securitySchemes".into(), json!([{ "type": "oauth2", "scopes": [] }]))])))
}

struct Validated {
    fields: Value,
    members: BTreeSet<Uuid>,
    categories: BTreeSet<Uuid>,
    items: BTreeSet<Uuid>,
}

fn canonical(value: &str, kind: NodeKind) -> Result<Uuid, ErrorData> {
    decode(value, kind)
        .or_else(|_| Uuid::parse_str(value))
        .ok()
        .filter(|id| !id.is_nil())
        .ok_or_else(bad_input)
}

fn text(value: &str, low: usize, high: usize) -> bool {
    (low..=high).contains(&value.len())
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn weights(rows: &[MemberWeight], members: &mut BTreeSet<Uuid>) -> Result<Vec<Value>, ErrorData> {
    let mut seen = BTreeSet::new();
    if rows.len() > 100 {
        return Err(bad_input());
    }
    rows.iter()
        .map(|row| {
            let id = canonical(&row.member_id, NodeKind::Member)?;
            if row.weight <= 0 || !seen.insert(id) {
                return Err(bad_input());
            }
            members.insert(id);
            Ok(json!({"memberId": encode(NodeKind::Member, id).as_str(), "weight": row.weight}))
        })
        .collect()
}

fn validate_adjustment(input: &Input) -> Result<Validated, ErrorData> {
    let member_allocations = input.member_allocations.as_deref().unwrap_or_default();
    if !matches!(input.intent, Intent::ProposeCorrection)
        || input.burden_only
        || input.time_only
        || input.occurred_on.is_some()
        || input.occurred_at.is_some()
        || input.merchant.is_some()
        || input.items.is_some()
        || !text(&input.idempotency_key, 1, 200)
        || !(1..i32::MAX).contains(&input.expected_revision)
        || input.replacement_total_yen.is_some_and(|total| {
            !(-bookkeeping_domain::MAX_YEN..=bookkeeping_domain::MAX_YEN).contains(&total)
        })
        || (input.replacement_total_yen.is_none()
            && input.payer.is_none()
            && member_allocations.is_empty())
    {
        return Err(bad_input());
    }
    let mut members = BTreeSet::new();
    let payer = match &input.payer {
        Some(Payer::Member { member_id }) => {
            let id = canonical(member_id, NodeKind::Member)?;
            members.insert(id);
            Some(json!({"kind":"member","member_id":id}))
        }
        Some(Payer::Shared) => Some(json!({"kind":"shared"})),
        Some(Payer::Unknown) => return Err(bad_input()),
        None => None,
    };
    let mut seen = BTreeSet::new();
    if member_allocations.len() > 100 {
        return Err(bad_input());
    }
    let allocations = member_allocations
        .iter()
        .map(|weight| {
            let id = canonical(&weight.member_id, NodeKind::Member)?;
            if weight.weight <= 0 || !seen.insert(id) {
                return Err(bad_input());
            }
            members.insert(id);
            Ok(json!({"memberId":id,"weight":weight.weight}))
        })
        .collect::<Result<Vec<_>, ErrorData>>()?;
    Ok(Validated {
        fields: json!({"mcpAdjustmentPatch":{
            "replacementTotalYen":input.replacement_total_yen,
            "payer":payer,
            "memberWeights":allocations,
        }}),
        members,
        categories: BTreeSet::new(),
        items: BTreeSet::new(),
    })
}

fn validate(input: &Input, previous: &PurchaseCommandResult) -> Result<Validated, ErrorData> {
    let member_allocations = input.member_allocations.as_deref().unwrap_or_default();
    if input.item_metadata.is_some() != matches!(input.intent, Intent::ProposeItemMetadata) {
        return Err(bad_input());
    }
    if input.cancel_item_id.is_some() != matches!(input.intent, Intent::ProposeItemCancellation) {
        return Err(bad_input());
    }
    if input.effective_adjustment {
        return validate_adjustment(input);
    }
    if input.replacement_total_yen.is_some() {
        return Err(bad_input());
    }
    if matches!(
        input.intent,
        Intent::ProposeCancellation | Intent::ProposeItemCancellation
    ) {
        if input.time_only
            || input.burden_only
            || input.occurred_on.is_some()
            || input.occurred_at.is_some()
            || input.merchant.is_some()
            || input.payer.is_some()
            || input.items.is_some()
            || !member_allocations.is_empty()
            || !text(&input.idempotency_key, 1, 200)
            || !(1..i32::MAX).contains(&input.expected_revision)
        {
            return Err(bad_input());
        }
        let item = input
            .cancel_item_id
            .as_deref()
            .map(|id| canonical(id, NodeKind::PurchaseItem))
            .transpose()?;
        if item.is_some_and(|id| !previous.items.iter().any(|i| i.id == id)) {
            return Err(bad_input());
        }
        return Ok(Validated {
            fields: if let Some(item) = item {
                json!({"itemCancellationPatch":item})
            } else {
                json!({"mcpCancelPatch":{"cancel":true}})
            },
            members: BTreeSet::new(),
            categories: BTreeSet::new(),
            items: item.into_iter().collect(),
        });
    }
    if let Some(metadata) = &input.item_metadata {
        if input.time_only
            || input.burden_only
            || input.occurred_on.is_some()
            || input.occurred_at.is_some()
            || input.merchant.is_some()
            || input.payer.is_some()
            || input.items.is_some()
            || !member_allocations.is_empty()
            || !text(&input.idempotency_key, 1, 200)
            || !(1..i32::MAX).contains(&input.expected_revision)
            || !(1..=100).contains(&metadata.len())
        {
            return Err(bad_input());
        }
        let mut rows = Vec::with_capacity(metadata.len());
        for item in metadata {
            let id = canonical(&item.item_id, NodeKind::PurchaseItem)?;
            let mut row = json!({"id":id});
            if let Some(name) = &item.name {
                row["name"] = json!(name);
            }
            if let Some(category) = &item.category_id {
                row["categoryId"] = json!(
                    category
                        .as_deref()
                        .map(|id| canonical(id, NodeKind::Category))
                        .transpose()?
                );
            }
            rows.push(row);
        }
        let patch: ItemMetadataPatch =
            serde_json::from_value(json!({"items":rows})).map_err(|_| bad_input())?;
        return Ok(Validated {
            members: BTreeSet::new(),
            categories: patch.category_ids().into_iter().collect(),
            items: patch.item_ids().into_iter().collect(),
            fields: json!({"itemMetadataPatch":patch}),
        });
    }
    if input.burden_only {
        if !matches!(input.intent, Intent::ProposeCorrection)
            || input.time_only
            || input.occurred_on.is_some()
            || input.occurred_at.is_some()
            || input.merchant.is_some()
            || input.payer.is_some()
            || input.items.is_some()
            || !(1..=100).contains(&member_allocations.len())
            || !text(&input.idempotency_key, 1, 200)
            || !(1..i32::MAX).contains(&input.expected_revision)
        {
            return Err(bad_input());
        }
        let mut members = BTreeSet::new();
        let allocations = member_allocations
            .iter()
            .map(|weight| {
                let id = canonical(&weight.member_id, NodeKind::Member)?;
                if weight.weight <= 0 || !members.insert(id) {
                    return Err(bad_input());
                }
                Ok(json!({"memberId":id,"weight":weight.weight}))
            })
            .collect::<Result<Vec<_>, ErrorData>>()?;
        return Ok(Validated {
            fields: json!({"mcpBurdenPatch":allocations}),
            members,
            categories: BTreeSet::new(),
            items: BTreeSet::new(),
        });
    }
    if input.time_only {
        if !matches!(input.intent, Intent::ProposeCorrection)
            || input.merchant.is_some()
            || input.payer.is_some()
            || input.items.is_some()
            || !member_allocations.is_empty()
            || !text(&input.idempotency_key, 1, 200)
            || !(1..i32::MAX).contains(&input.expected_revision)
        {
            return Err(bad_input());
        }
        let (time, precision) =
            purchase_time(input.occurred_on.as_deref(), input.occurred_at.as_deref())
                .ok_or_else(bad_input)?;
        use bookkeeping_domain::purchase_commands::DatePrecision;
        let (summary_time, precision, patch) = match precision {
            DatePrecision::DateOnly => (
                time.with_timezone(&tokyo()).to_rfc3339(),
                "DATE_ONLY",
                json!({"occurredOn":input.occurred_on}),
            ),
            DatePrecision::DateTime => {
                let time = time.to_rfc3339();
                (time.clone(), "DATE_TIME", json!({"occurredAt":time}))
            }
        };
        return Ok(Validated {
            fields: json!({
                "occurredAt":summary_time, "datePrecision":precision, "mcpTimePatch":patch
            }),
            members: BTreeSet::new(),
            categories: BTreeSet::new(),
            items: BTreeSet::new(),
        });
    }
    let input_items = input.items.as_ref().ok_or_else(bad_input)?;
    if input
        .merchant
        .as_deref()
        .is_some_and(|merchant| !text(merchant, 0, 240))
        || !text(&input.idempotency_key, 1, 200)
        || !(1..i32::MAX).contains(&input.expected_revision)
        || !(1..=100).contains(&input_items.len())
    {
        return Err(bad_input());
    }

    let mut members = BTreeSet::new();
    let mut recording = json!({});
    if let Some(payer) = &input.payer {
        recording["payer"] = match payer {
            Payer::Member { member_id } => {
                let id = canonical(member_id, NodeKind::Member)?;
                if previous.payer != Some(PurchasePayer::Member(id)) {
                    members.insert(id);
                }
                json!({"kind": "MEMBER", "memberId": encode(NodeKind::Member, id).as_str()})
            }
            Payer::Shared => json!({"kind": "SHARED"}),
            Payer::Unknown => json!({"kind": "UNKNOWN"}),
        };
    }
    if let Some(member_allocations) = &input.member_allocations {
        recording["memberAllocations"] = json!(weights(member_allocations, &mut members)?);
    }
    let mut categories = BTreeSet::new();
    let mut items = BTreeSet::new();
    let mut total = 0_i64;
    let old_lines = previous
        .items
        .iter()
        .map(|line| (line.id, line))
        .collect::<std::collections::BTreeMap<_, _>>();
    let lines = input_items
        .iter()
        .map(|row| {
            if !text(&row.name, 1, 240) {
                return Err(bad_input());
            }
            total = total.checked_add(row.amount_yen).ok_or_else(bad_input)?;
            let item = row
                .item_id
                .as_deref()
                .map(|id| canonical(id, NodeKind::PurchaseItem))
                .transpose()?;
            if item.is_some_and(|id| !items.insert(id)) {
                return Err(bad_input());
            }
            let category = row
                .category_id
                .as_deref()
                .map(|id| canonical(id, NodeKind::Category))
                .transpose()?;
            categories.extend(category);
            let previous = item.map(|id| old_lines.get(&id).copied().ok_or_else(bad_input)).transpose()?;
            let quantity = match row.quantity.as_ref() {
                Some(Some(quantity)) => Some(quantity.graphql().ok_or_else(bad_input)?),
                Some(None) => None,
                None => previous.and_then(|line| Some(graphql_measure(
                    line.quantity_numerator?, line.quantity_denominator?, line.quantity_unit.as_deref()?,
                ))),
            };
            let unit_price = match row.printed_unit_price.as_ref() {
                Some(Some(price)) => Some(price.graphql().ok_or_else(bad_input)?),
                Some(None) => None,
                None => previous.and_then(|line| Some(json!({
                    "amountYen": line.printed_unit_price_yen?,
                    "basis": graphql_measure(
                        line.printed_unit_price_quantity_numerator?, line.printed_unit_price_quantity_denominator?,
                        line.printed_unit_price_unit.as_deref()?,
                    ),
                }))),
            };
            let mut value = json!({
                "name": row.name,
                "amountYen": row.amount_yen,
                "categoryId": category.map(|id| encode(NodeKind::Category, id)),
                "productVariantId": previous.and_then(|line| line.product_variant_id)
                    .map(|id| encode(NodeKind::ProductVariant, id)),
                "quantity": quantity,
                "printedUnitPrice": unit_price,
            });
            if let Some(allocations) = &row.member_allocations {
                value["memberAllocations"] = json!(weights(allocations, &mut members)?);
            }
            Ok(json!({"id": item.map(|id| encode(NodeKind::PurchaseItem, id)), "value": value}))
        })
        .collect::<Result<Vec<_>, ErrorData>>()?;
    let (occurred_at, date_precision) =
        match (input.occurred_on.as_deref(), input.occurred_at.as_deref()) {
            (None, None) => (previous.occurred_at, previous.date_precision.as_str()),
            (date, timestamp) => {
                let (time, precision) = purchase_time(date, timestamp).ok_or_else(bad_input)?;
                match precision {
                    bookkeeping_domain::purchase_commands::DatePrecision::DateTime => {
                        (time, "DATE_TIME")
                    }
                    bookkeeping_domain::purchase_commands::DatePrecision::DateOnly
                        if time.with_timezone(&tokyo()).date_naive()
                            == previous.occurred_at.with_timezone(&tokyo()).date_naive() =>
                    {
                        (previous.occurred_at, previous.date_precision.as_str())
                    }
                    bookkeeping_domain::purchase_commands::DatePrecision::DateOnly => {
                        (time, "DATE_ONLY")
                    }
                }
            }
        };
    let occurred_at = if date_precision == "DATE_ONLY" {
        occurred_at.with_timezone(&tokyo()).to_rfc3339()
    } else {
        occurred_at.to_rfc3339()
    };
    Ok(Validated {
        fields: json!({"merchant":input.merchant.as_deref().unwrap_or(&previous.merchant),"occurredAt":occurred_at,
            "datePrecision":date_precision,"recording":recording,"items":lines}),
        members,
        categories,
        items,
    })
}

const EDIT: &str = "mutation($input: EditPendingPurchaseInput!) {
  editPendingPurchase(input: $input) {
    __typename
    ... on CreatePurchaseSuccess { result { id revision reviewStatus totalYen } }
    ... on CreatePurchaseUserError { code message }
  }
}";

pub(super) async fn run(
    schema: &Schema,
    pool: &PgPool,
    households: &[HouseholdContext],
    arguments: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input: Input = serde_json::from_value(Value::Object(arguments.unwrap_or_default()))
        .map_err(|_| bad_input())?;
    let actor = households
        .iter()
        .find(|household| household.household_id == input.household_id)
        .ok_or_else(|| ErrorData::invalid_params("The household is unavailable.", None))?;
    let purchase_id = canonical(&input.purchase_id, NodeKind::Purchase)?;
    let previous = load_purchase_command_result(pool, input.household_id, purchase_id)
        .await
        .map_err(|error| match error {
            PurchaseCommandResultError::PurchaseNotFound => {
                ErrorData::invalid_params("The purchase is unavailable.", None)
            }
            _ => ErrorData::internal_error("The purchase could not be loaded.", None),
        })?;
    let validated = validate(&input, &previous)?;
    match input.intent {
        Intent::EditPending => {
            let mut fields = validated.fields;
            fields["householdId"] = json!(encode_household_id(input.household_id).as_str());
            fields["purchaseId"] = json!(encode(NodeKind::Purchase, purchase_id).as_str());
            fields["expectedRevision"] = json!(input.expected_revision);
            fields["idempotencyKey"] = json!(input.idempotency_key);
            let response = schema
                .execute(
                    Request::new(EDIT)
                        .data(Actor(actor.actor_id))
                        .variables(Variables::from_json(json!({"input": fields}))),
                )
                .await;
            if !response.errors.is_empty() {
                return Err(ErrorData::internal_error(
                    "The pending purchase could not be updated.",
                    None,
                ));
            }
            let updated = response.data.into_json().map_err(|_| {
                ErrorData::internal_error("The pending purchase update could not be encoded.", None)
            })?;
            let result = &updated["editPendingPurchase"];
            if result["__typename"] != "CreatePurchaseSuccess" {
                return Err(ErrorData::invalid_params(
                    result["message"]
                        .as_str()
                        .unwrap_or("Reload the purchase and check its status and revision.")
                        .to_owned(),
                    Some(json!({"code": result["code"]})),
                ));
            }
            Ok(CallToolResult::structured(
                json!({"purchase": result["result"],"confirmed":false}),
            ))
        }
        Intent::ProposeCorrection
        | Intent::ProposeCancellation
        | Intent::ProposeItemCancellation
        | Intent::ProposeItemMetadata => {
            let id = record(
                pool,
                proposal(input, actor.actor_id, purchase_id, validated)?,
            )
            .await
            .map_err(|error| proposal_tool_error(error, None))?;
            Ok(CallToolResult::structured(
                json!({"purchase_id":encode(NodeKind::Purchase, purchase_id).as_str(),"proposal_id":id,"applied":false}),
            ))
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchInput {
    household_id: String,
    idempotency_key: String,
    corrections: Vec<Map<String, Value>>,
}

fn proposal(
    input: Input,
    actor_id: Uuid,
    purchase_id: Uuid,
    validated: Validated,
) -> Result<CorrectionProposalInput, ErrorData> {
    let reason = input
        .reason
        .filter(|reason| {
            text(
                reason,
                1,
                if input.burden_only
                    || input.effective_adjustment
                    || matches!(
                        input.intent,
                        Intent::ProposeItemCancellation | Intent::ProposeItemMetadata
                    )
                {
                    500
                } else {
                    2000
                },
            )
        })
        .ok_or_else(bad_input)?;
    Ok(CorrectionProposalInput {
        household_id: input.household_id,
        actor_id,
        purchase_id,
        expected_revision: i64::from(input.expected_revision),
        idempotency_key: input.idempotency_key,
        reason,
        proposed: validated.fields,
        member_ids: validated.members.into_iter().collect(),
        category_ids: validated.categories.into_iter().collect(),
        item_ids: validated.items.into_iter().collect(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebItemReplacement {
    merchant: Option<String>,
    occurred_on: Option<String>,
    occurred_at: Option<String>,
    payer: Payer,
    items: Vec<Item>,
}

pub(crate) fn prepare_web_item_replacement(
    replacement: WebItemReplacement,
    current: &PurchaseCommandResult,
    actor_id: Uuid,
    reason: String,
    idempotency_key: String,
) -> Result<CorrectionProposalInput, CorrectionProposalError> {
    let invalid = |_| CorrectionProposalError::InvalidReference;
    let input = Input {
        household_id: current.household_id,
        purchase_id: current.id.to_string(),
        expected_revision: i32::try_from(current.revision)
            .map_err(|_| CorrectionProposalError::InvalidReference)?,
        intent: Intent::ProposeCorrection,
        cancel_item_id: None,
        item_metadata: None,
        occurred_on: replacement.occurred_on,
        occurred_at: replacement.occurred_at,
        merchant: replacement.merchant,
        payer: Some(replacement.payer),
        time_only: false,
        burden_only: false,
        effective_adjustment: false,
        replacement_total_yen: None,
        member_allocations: None,
        items: Some(replacement.items),
        reason: Some(reason),
        idempotency_key,
    };
    let mut validated = validate(&input, current).map_err(invalid)?;
    if current.items.len() != validated.items.len()
        || current
            .items
            .iter()
            .any(|item| item.member_allocations.is_empty())
    {
        return Err(CorrectionProposalError::InvalidReference);
    }
    if let Some(day) = input.occurred_on.as_deref() {
        let (time, _) =
            purchase_time(Some(day), None).ok_or(CorrectionProposalError::InvalidReference)?;
        validated.fields["occurredAt"] = json!(time.with_timezone(&tokyo()).to_rfc3339());
        validated.fields["datePrecision"] = json!("DATE_ONLY");
    }
    // Webの下書きを共有一覧から除外するにはwebPatchキーが必要なので、選択的な変更を持たない置換案ではnullを保存する。
    validated.fields["webPatch"] = Value::Null;
    proposal(input, actor_id, current.id, validated).map_err(invalid)
}

pub(super) fn batch_tool() -> Tool {
    let mut entry = update_schema();
    let entry_properties = entry["properties"]
        .as_object_mut()
        .expect("operation properties");
    for key in [
        "household_id",
        "intent",
        "idempotency_key",
        "cancel_item_id",
    ] {
        entry_properties.remove(key);
    }
    entry["required"] = json!(["purchase_id", "expected_revision", "reason"]);
    entry["allOf"] = correction_constraints(false);
    Tool::new(
        BATCH_NAME,
        "Create up to 100 proposals for distinct confirmed purchases in one household. Each correction can use the same replacement, time_only, burden_only, or effective_adjustment mode as update_purchase with propose_correction. Use item_metadata to change only the active items' names or categories without changing amounts or allocations. Household and idempotency key are shared by the batch. If any purchase, revision, or reference is invalid nothing is created. This never edits or approves purchases, including zero-net changes.",
        Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("additionalProperties".into(), json!(false)),
            ("required".into(), json!(["household_id","idempotency_key","corrections"])),
            ("properties".into(), json!({
                "household_id":{"type":"string","minLength":1,"maxLength":128},
                "idempotency_key":{"type":"string","minLength":1,"maxLength":200},
                "corrections":{"type":"array","minItems":1,"maxItems":MAX_BATCH_PROPOSALS,"items":entry}
            })),
        ])),
    )
    .with_annotations(ToolAnnotations::new().read_only(false).destructive(false).idempotent(true).open_world(false))
    .with_meta(MetaObject(Map::from_iter([("securitySchemes".into(),json!([{"type":"oauth2","scopes":[]}]))])))
}

pub(super) async fn propose_batch(
    pool: &PgPool,
    households: &[HouseholdContext],
    arguments: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let batch = serde_json::from_value::<BatchInput>(Value::Object(arguments.unwrap_or_default()))
        .map_err(|_| bad_input())?;
    let household_id = canonical(&batch.household_id, NodeKind::Household)?;
    let member_id = households
        .iter()
        .find(|row| row.household_id == household_id)
        .map(|row| row.actor_id)
        .ok_or_else(|| proposal_tool_error(CorrectionProposalError::NotFound, None))?;
    let proposals = record_proposals(
        pool,
        ProposalActor {
            household_id,
            member_id,
        },
        batch,
        BatchScope::Shared,
    )
    .await
    .map_err(|failure| match failure {
        BatchProposalError {
            index: None,
            error: CorrectionProposalError::InvalidReference,
        } => bad_input(),
        BatchProposalError { index, error } => proposal_tool_error(error, index),
    })?;
    Ok(CallToolResult::structured(batch_json(proposals)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct WebTimeBatch {
    household_id: String,
    idempotency_key: Uuid,
    reason: String,
    corrections: Vec<WebTimeCorrection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WebTimeCorrection {
    purchase_id: String,
    expected_revision: i32,
    occurred_at: String,
}

pub(crate) async fn propose_web_times(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<WebTimeBatch>,
) -> Response {
    let Ok(household_id) = canonical(&input.household_id, NodeKind::Household) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !(1..=MAX_BATCH_PROPOSALS).contains(&input.corrections.len())
        || input.idempotency_key.is_nil()
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let member_id = principal.member_id;
    let Ok(mut conn) = state.pool.get().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if let Err(response) = require_household_member(&mut conn, household_id, member_id).await {
        return response;
    }
    drop(conn);
    with_no_store(
        web_times(
            &state.pool,
            ProposalActor {
                household_id,
                member_id,
            },
            input,
        )
        .await,
    )
}

async fn web_times(pool: &PgPool, actor: ProposalActor, input: WebTimeBatch) -> Response {
    let batch = BatchInput {
        household_id: input.household_id,
        idempotency_key: format!("web-time/{}", input.idempotency_key),
        corrections: input
            .corrections
            .into_iter()
            .map(|row| {
                Map::from_iter([
                    ("purchase_id".into(), json!(row.purchase_id)),
                    ("expected_revision".into(), json!(row.expected_revision)),
                    ("occurred_at".into(), json!(row.occurred_at)),
                    ("reason".into(), json!(&input.reason)),
                    ("time_only".into(), json!(true)),
                ])
            })
            .collect(),
    };
    match record_proposals(pool, actor, batch, BatchScope::PrivateWebTime).await {
        Ok(proposals) => Json(batch_json(proposals)).into_response(),
        Err(BatchProposalError { index, error }) => {
            let (status, code, message) = match error {
                CorrectionProposalError::NotFound => (
                    StatusCode::NOT_FOUND,
                    "unavailable",
                    "会計が見つかりません。",
                ),
                CorrectionProposalError::Conflict => (
                    StatusCode::CONFLICT,
                    "correction_conflict",
                    "会計が更新されたか確定済みではなくなりました。帳簿を開き直してください。",
                ),
                CorrectionProposalError::InvalidReference => (
                    StatusCode::BAD_REQUEST,
                    "invalid_correction",
                    "会計の選択、時刻、訂正の理由を確認してください。",
                ),
                CorrectionProposalError::Blocked(CorrectionBlock::ReplacementDate) => (
                    StatusCode::BAD_REQUEST,
                    CorrectionBlock::ReplacementDate.code(),
                    "会計日と同じ日の時刻を指定してください。",
                ),
                CorrectionProposalError::Blocked(reason @ CorrectionBlock::FutureTime) => {
                    (StatusCode::BAD_REQUEST, reason.code(), reason.japanese())
                }
                CorrectionProposalError::Blocked(reason) => {
                    (StatusCode::CONFLICT, reason.code(), reason.japanese())
                }
                CorrectionProposalError::Persistence => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "unavailable",
                    "訂正を保存できませんでした。時間をおいてもう一度お試しください。",
                ),
            };
            (
                status,
                Json(json!({"code": code, "message": message, "correctionIndex": index})),
            )
                .into_response()
        }
    }
}

#[derive(Clone, Copy)]
enum BatchScope {
    Shared,
    PrivateWebTime,
}

async fn record_proposals(
    pool: &PgPool,
    actor: ProposalActor,
    batch: BatchInput,
    scope: BatchScope,
) -> Result<Vec<BatchProposal>, BatchProposalError> {
    let batch_error = |error| BatchProposalError { index: None, error };
    if !text(&batch.idempotency_key, 1, 200)
        || !(1..=MAX_BATCH_PROPOSALS).contains(&batch.corrections.len())
    {
        return Err(batch_error(CorrectionProposalError::InvalidReference));
    }
    let ProposalActor {
        household_id,
        member_id,
    } = actor;
    let raw = Value::Array(
        batch
            .corrections
            .iter()
            .cloned()
            .map(Value::Object)
            .collect(),
    );
    let key_scope = match scope {
        BatchScope::Shared => raw,
        BatchScope::PrivateWebTime => json!(["web-time", raw]),
    };
    let fingerprint: [u8; 32] = Sha256::digest(
        serde_json::to_vec(&ordered_json(key_scope))
            .map_err(|_| batch_error(CorrectionProposalError::Persistence))?,
    )
    .into();
    if let Some(previous) = find_batch(pool, actor, batch.idempotency_key.clone(), fingerprint)
        .await
        .map_err(batch_error)?
    {
        return Ok(previous);
    }
    let mut requests = Vec::with_capacity(batch.corrections.len());
    let mut purchase_ids = BTreeSet::new();
    for (index, mut values) in batch.corrections.into_iter().enumerate() {
        let at_row = |error| BatchProposalError {
            index: Some(index),
            error,
        };
        let invalid = || at_row(CorrectionProposalError::InvalidReference);
        let intent = if matches!(scope, BatchScope::Shared) && values.contains_key("item_metadata")
        {
            "propose_item_metadata"
        } else {
            "propose_correction"
        };
        for (key, value) in [
            ("household_id", json!(household_id)),
            ("intent", json!(intent)),
            ("idempotency_key", json!(&batch.idempotency_key)),
        ] {
            if values.insert(key.into(), value).is_some() {
                return Err(invalid());
            }
        }
        let input: Input = serde_json::from_value(Value::Object(values)).map_err(|_| invalid())?;
        let purchase_id =
            canonical(&input.purchase_id, NodeKind::Purchase).map_err(|_| invalid())?;
        if !purchase_ids.insert(purchase_id) {
            return Err(invalid());
        }
        let previous = load_purchase_command_result(pool, household_id, purchase_id)
            .await
            .map_err(|error| {
                at_row(match error {
                    PurchaseCommandResultError::PurchaseNotFound => {
                        CorrectionProposalError::NotFound
                    }
                    _ => CorrectionProposalError::Persistence,
                })
            })?;
        if previous.revision != i64::from(input.expected_revision) {
            return Err(at_row(CorrectionProposalError::Conflict));
        }
        let mut validated = validate(&input, &previous).map_err(|_| invalid())?;
        if matches!(scope, BatchScope::PrivateWebTime) {
            let patch = validated
                .fields
                .as_object_mut()
                .and_then(|fields| fields.remove("mcpTimePatch"))
                .ok_or_else(invalid)?;
            // プレビューを閉じても既存の共有提案が失効しないよう、Webの未承認案として記録する。
            validated.fields["webPatch"] = patch;
            validated.fields["webTimeOnly"] = json!(true);
        }
        requests.push(proposal(input, member_id, purchase_id, validated).map_err(|_| invalid())?);
    }
    match record_batch(
        pool,
        actor,
        batch.idempotency_key.clone(),
        fingerprint,
        requests,
    )
    .await
    {
        Ok(proposed) => Ok(proposed),
        Err(error) => {
            if error.index.is_none()
                && matches!(&error.error, CorrectionProposalError::Conflict)
                && let Some(saved) = find_batch(pool, actor, batch.idempotency_key, fingerprint)
                    .await
                    .map_err(batch_error)?
            {
                return Ok(saved);
            }
            Err(error)
        }
    }
}

fn ordered_json(value: Value) -> Value {
    match value {
        Value::Object(mut values) => {
            values.sort_keys();
            for value in values.values_mut() {
                *value = ordered_json(value.take());
            }
            Value::Object(values)
        }
        Value::Array(rows) => Value::Array(rows.into_iter().map(ordered_json).collect()),
        value => value,
    }
}

fn batch_json(proposals: Vec<BatchProposal>) -> Value {
    json!({
        "proposals":proposals.into_iter().map(|proposal| json!({
            "purchase_id":encode(NodeKind::Purchase,proposal.purchase_id).as_str(),
            "proposal_id":proposal.proposal_id,
        })).collect::<Vec<_>>(),
        "applied":false,
    })
}

fn proposal_tool_error(error: CorrectionProposalError, index: Option<usize>) -> ErrorData {
    let (code, message) = match error {
        CorrectionProposalError::NotFound => {
            ("UNAVAILABLE", "The purchase or household is unavailable.")
        }
        CorrectionProposalError::InvalidReference => (
            "INVALID_CORRECTION",
            "Check the purchase fields, item IDs, and allocations.",
        ),
        CorrectionProposalError::Conflict => (
            "CORRECTION_CONFLICT",
            "Check that the purchase is still confirmed at the expected revision and reuse the same idempotency key only with the same request.",
        ),
        CorrectionProposalError::Blocked(reason) => (reason.code(), reason.english()),
        CorrectionProposalError::Persistence => {
            return ErrorData::internal_error("The correction proposal could not be saved.", None);
        }
    };
    let detail = json!({"code":code,"correction_index":index});
    ErrorData::invalid_params(message, Some(detail))
}

fn bad_input() -> ErrorData {
    ErrorData::invalid_params(
        "Check the purchase fields, item IDs, and allocations.",
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookkeeping_domain::review::ReviewStatus;
    use chrono::{DateTime, Utc};
    use cross_context_postgres::purchase_command_result::PurchaseItemCommandResult;

    #[test]
    fn update_preserves_existing_time_and_measure_only_for_the_same_item_id() {
        let household_id = Uuid::from_u128(1);
        let purchase_id = Uuid::from_u128(2);
        let item_id = Uuid::from_u128(3);
        let occurred_at = "2026-12-18T23:12:00Z".parse::<DateTime<Utc>>().unwrap();
        let existing = PurchaseCommandResult {
            id: purchase_id,
            household_id,
            occurred_at,
            date_precision: "DATE_TIME".into(),
            merchant: "Shop".into(),
            origin: "MANUAL".into(),
            status: "DRAFT".into(),
            review_status: ReviewStatus::Pending,
            revision: 2,
            created_at: occurred_at,
            updated_at: occurred_at,
            has_evidence: false,
            source_kinds: vec![],
            total_yen: 400,
            correction_amount_yen: 0,
            correction_count: 0,
            remaining_refundable_amount_yen: 400,
            payments: vec![],
            payer: None,
            recorded_adjustments: vec![],
            effective_settlement: None,
            items: vec![PurchaseItemCommandResult {
                id: item_id,
                name: "Item".into(),
                amount_yen: 400,
                category_id: None,
                product_variant_id: None,
                revision: 1,
                quantity_numerator: Some(2),
                quantity_denominator: Some(1),
                quantity_unit: Some("個".into()),
                printed_unit_price_yen: Some(200),
                printed_unit_price_quantity_numerator: Some(1),
                printed_unit_price_quantity_denominator: Some(1),
                printed_unit_price_unit: Some("個".into()),
                allocations: vec![],
                member_allocations: vec![],
                tags: vec![],
                remaining_refundable_amount_yen: 400,
            }],
        };
        let mut payload = json!({
            "household_id":household_id, "purchase_id":purchase_id, "expected_revision":2,
            "intent":"edit_pending", "occurred_on":"2026-12-19", "payer":{"kind":"unknown"},
            "items":[{"item_id":item_id, "name":"Renamed", "amount_yen":400}, {"name":"New", "amount_yen":25}],
            "idempotency_key":"edit-purchase",
        });
        let command = validate(&serde_json::from_value(payload.clone()).unwrap(), &existing)
            .unwrap()
            .fields;
        assert_eq!(command["occurredAt"], occurred_at.to_rfc3339());
        assert_eq!(command["datePrecision"], "DATE_TIME");
        assert_eq!(command["merchant"], "Shop");
        assert_eq!(command["items"][0]["value"]["quantity"]["numerator"], "2");
        assert_eq!(
            command["items"][0]["value"]["printedUnitPrice"]["amountYen"],
            200
        );
        assert!(command["items"][1]["value"]["quantity"].is_null());
        payload["items"][0]["item_id"] = json!(Uuid::from_u128(4));
        assert!(validate(&serde_json::from_value(payload).unwrap(), &existing).is_err());
    }
}

#[cfg(test)]
#[path = "mcp_batch_correction_proposals_db_test.rs"]
mod batch_tests;

#[cfg(test)]
#[path = "mcp_pending_allocation_db_test.rs"]
mod pending_allocation_db_test;

#[cfg(test)]
#[path = "mcp_item_cancellation_db_test.rs"]
mod item_cancellation_tests;
