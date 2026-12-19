use std::{collections::BTreeSet, sync::Arc};

use async_graphql::{Request, Variables};
use chrono::{FixedOffset, NaiveDate, TimeZone};
use cross_context_postgres::mcp_purchase_correction_proposals::{
    CorrectionProposalError, CorrectionProposalInput, record,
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
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::HouseholdContext;

pub(super) const NAME: &str = "update_purchase";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Intent {
    EditPending,
    ProposeCorrection,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Payer {
    Member { member_id: String },
    Shared,
    Unknown,
}

#[derive(Deserialize)]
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
    #[serde(default)]
    member_allocations: Vec<MemberWeight>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    household_id: Uuid,
    purchase_id: String,
    expected_revision: i32,
    intent: Intent,
    occurred_on: NaiveDate,
    merchant: String,
    payer: Payer,
    #[serde(default)]
    member_allocations: Vec<MemberWeight>,
    items: Vec<Item>,
    reason: Option<String>,
    idempotency_key: String,
}

pub(super) fn tool() -> Tool {
    let weights = json!({"type":"array","maxItems":100,"items":{
        "type":"object","additionalProperties":false,"required":["member_id","weight"],
        "properties":{"member_id":{"type":"string"},"weight":{"type":"integer","minimum":1,"maximum":2147483647}}
    }});
    let schema = json!({
        "type":"object","additionalProperties":false,
        "required":["household_id","purchase_id","expected_revision","intent","occurred_on","merchant","payer","items","idempotency_key"],
        "properties":{
            "household_id":{"type":"string","format":"uuid"},
            "purchase_id":{"type":"string"},
            "expected_revision":{"type":"integer","minimum":1,"maximum":2147483646},
            "intent":{"enum":["edit_pending","propose_correction"]},
            "occurred_on":{"type":"string","format":"date"},
            "merchant":{"type":"string","maxLength":240},
            "payer":{"oneOf":[
                {"type":"object","required":["kind","member_id"],"additionalProperties":false,
                 "properties":{"kind":{"const":"member"},"member_id":{"type":"string"}}},
                {"type":"object","required":["kind"],"additionalProperties":false,
                 "properties":{"kind":{"enum":["shared","unknown"]}}}
            ]},
            "member_allocations": weights,
            "items":{"type":"array","minItems":1,"maxItems":100,"items":{
                "type":"object","additionalProperties":false,"required":["name","amount_yen"],
                "properties":{"item_id":{"type":"string"},"name":{"type":"string","maxLength":240},
                    "amount_yen":{"type":"integer"},"category_id":{"type":"string"},
                    "member_allocations":weights}
            }},
            "reason":{"type":"string","maxLength":2000,"description":"Required when proposing a correction to a confirmed purchase."},
            "idempotency_key":{"type":"string","minLength":1,"maxLength":200}
        }
    });
    Tool::new(NAME, "Replace the submitted fields of a pending purchase without confirming it, or separately record a proposed replacement for a confirmed purchase. A proposal never changes the recorded purchase or settlement. Preserve item IDs for existing lines and supply all items.",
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

fn validate(input: &Input) -> Result<Validated, ErrorData> {
    if !text(&input.merchant, 0, 240)
        || !text(&input.idempotency_key, 1, 200)
        || !(1..i32::MAX).contains(&input.expected_revision)
        || !(1..=100).contains(&input.items.len())
    {
        return Err(bad_input());
    }

    let mut members = BTreeSet::new();
    let payer = match &input.payer {
        Payer::Member { member_id } => {
            let id = canonical(member_id, NodeKind::Member)?;
            members.insert(id);
            json!({"kind": "MEMBER", "memberId": encode(NodeKind::Member, id).as_str()})
        }
        Payer::Shared => json!({"kind": "SHARED"}),
        Payer::Unknown => json!({"kind": "UNKNOWN"}),
    };
    let allocation = weights(&input.member_allocations, &mut members)?;
    let mut categories = BTreeSet::new();
    let mut items = BTreeSet::new();
    let mut total = 0_i64;
    let lines = input
        .items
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
            let member_allocations = weights(&row.member_allocations, &mut members)?;
            Ok(
                json!({"id": item.map(|id| encode(NodeKind::PurchaseItem, id)),
                  "value": {"name": row.name, "amountYen": row.amount_yen,
                            "categoryId": category.map(|id| encode(NodeKind::Category, id)),
                            "memberAllocations": member_allocations}}),
            )
        })
        .collect::<Result<Vec<_>, ErrorData>>()?;
    let jst = FixedOffset::east_opt(9 * 3600).expect("JST offset is valid");
    let date = input
        .occurred_on
        .and_hms_opt(0, 0, 0)
        .ok_or_else(bad_input)?;
    let occurred_at = jst
        .from_local_datetime(&date)
        .single()
        .ok_or_else(bad_input)?;
    Ok(Validated {
        fields: json!({"merchant":input.merchant,"occurredAt":occurred_at.to_rfc3339(),
            "datePrecision":"DATE_ONLY","recording":{"payer":payer,"memberAllocations":allocation},"items":lines}),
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
    let validated = validate(&input)?;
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
        Intent::ProposeCorrection => {
            let reason = input
                .reason
                .filter(|reason| text(reason, 1, 2000))
                .ok_or_else(bad_input)?;
            let id = record(
                pool,
                CorrectionProposalInput {
                    household_id: input.household_id,
                    actor_id: actor.actor_id,
                    purchase_id,
                    expected_revision: i64::from(input.expected_revision),
                    idempotency_key: input.idempotency_key,
                    reason,
                    proposed: validated.fields,
                    member_ids: validated.members.into_iter().collect(),
                    category_ids: validated.categories.into_iter().collect(),
                    item_ids: validated.items.into_iter().collect(),
                },
            )
            .await
            .map_err(|error| match error {
                CorrectionProposalError::Conflict => ErrorData::invalid_params(
                    "Reload the confirmed purchase before proposing a correction.",
                    None,
                ),
                CorrectionProposalError::InvalidReference => bad_input(),
                CorrectionProposalError::NotFound => {
                    ErrorData::invalid_params("The purchase is unavailable.", None)
                }
                CorrectionProposalError::Persistence => {
                    ErrorData::internal_error("The correction proposal could not be saved.", None)
                }
            })?;
            Ok(CallToolResult::structured(
                json!({"purchase_id":purchase_id,"proposal_id":id,"applied":false}),
            ))
        }
    }
}

fn bad_input() -> ErrorData {
    ErrorData::invalid_params(
        "Check the purchase fields, item IDs, and allocations.",
        None,
    )
}
