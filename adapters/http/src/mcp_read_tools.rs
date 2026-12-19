use async_graphql::{Request, Variables};
use cross_context_postgres::create_purchase_workflow::find_mcp_purchase_registration;
use horse_graphql_api::{
    Actor, Schema, encode_household_id,
    node_id::{NodeKind, decode, encode},
};
use horse_postgres_common::PgPool;
use rmcp::{ErrorData, model::CallToolResult};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{
    HouseholdContext,
    pending_purchase_tool::valid_purchase_registration_key,
    pending_review_reads::{self, PendingFilters},
};

#[path = "mcp_read_store.rs"]
mod store;

pub(super) struct ReadTool {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: ReadParameters,
}

#[derive(Clone, Copy)]
pub(super) enum ReadParameters {
    Context,
    Purchases,
    Purchase,
    Observations,
    Settlement,
    Items,
    DuplicateCandidates,
    Pending,
}

pub(super) const READ_TOOLS: [ReadTool; 8] = [
    ReadTool {
        name: "get_household_context",
        description: "List households visible to this user, or supply household_id for members, categories, burden defaults and their history, and payment hints.",
        parameters: ReadParameters::Context,
    },
    ReadTool {
        name: "search_purchases",
        description: "Search purchases with line items, evidence and confidence, and confirmation in a household visible to this user. Use a next-page cursor from the previous result to continue.",
        parameters: ReadParameters::Purchases,
    },
    ReadTool {
        name: "get_purchase",
        description: "Read a purchase by purchase_id, or recover the ID of your own MCP purchase by the original idempotency_key after an ambiguous failure. A not_found registration does not prove the original request is no longer in progress.",
        parameters: ReadParameters::Purchase,
    },
    ReadTool {
        name: "list_unmatched_observations",
        description: "List statement or receipt observations not yet matched in a household visible to this user, with pagination.",
        parameters: ReadParameters::Observations,
    },
    ReadTool {
        name: "get_settlement",
        description: "Read current unsettled balances, confirmed and pending effects, and amounts without an identified payer. Includes up to 25 recent shared deposits with notes. Optionally return a monthly view.",
        parameters: ReadParameters::Settlement,
    },
    ReadTool {
        name: "search_items",
        description: "Find line items by a literal, case-insensitive partial name and read their categories and allocations.",
        parameters: ReadParameters::Items,
    },
    ReadTool {
        name: "find_duplicate_candidates",
        description: "Always call before writing. Compare existing purchases and observations by local date, JPY amount, and merchant; inspect their evidence and decide whether to link or create. Results do not determine duplicates.",
        parameters: ReadParameters::DuplicateCandidates,
    },
    ReadTool {
        name: "list_pending_reviews",
        description: "List pending purchases by shop, evidence source, reason and amount. Returns total count, amount and estimated unsettled effect for all matches.",
        parameters: ReadParameters::Pending,
    },
];

impl ReadParameters {
    pub(super) fn input_schema(self) -> Map<String, Value> {
        let household = json!({ "type": "string", "format": "uuid" });
        let cursor = json!({ "type": "string", "maxLength": 2048 });
        let page_size = json!({ "type": "integer", "minimum": 1, "maximum": 25, "default": 10 });
        let (properties, required) = match self {
            Self::Context => (json!({ "household_id": household }), json!([])),
            Self::Purchases => (
                json!({
                    "household_id": household,
                    "search": { "type": "string", "maxLength": 200 },
                    "from": { "type": "string", "format": "date-time" },
                    "to": { "type": "string", "format": "date-time" },
                    "minimum_amount_yen": { "type": "integer", "minimum": 0 },
                    "maximum_amount_yen": { "type": "integer", "minimum": 0 },
                    "review_status": { "type": "string", "enum": ["PENDING", "CONFIRMED", "REJECTED"] },
                    "after": cursor,
                    "first": page_size,
                }),
                json!(["household_id"]),
            ),
            Self::Purchase => (
                json!({
                    "household_id": household,
                    "purchase_id": { "type": "string", "maxLength": 100, "description": "Purchase ID returned by create_purchase or search_purchases. Do not supply idempotency_key as well." },
                    "idempotency_key": { "type": "string", "minLength": 1, "maxLength": 200, "description": "Exact idempotency_key originally supplied to create_purchase, when its resulting purchase_id is unknown." },
                }),
                json!(["household_id"]),
            ),
            Self::Observations => (
                json!({ "household_id": household, "after": cursor, "first": page_size }),
                json!(["household_id"]),
            ),
            Self::Items => (
                json!({
                    "household_id": household,
                    "name": { "type": "string", "minLength": 1, "maxLength": 200 },
                    "after": { "type": "string", "format": "uuid" },
                    "first": page_size,
                }),
                json!(["household_id", "name"]),
            ),
            Self::DuplicateCandidates => (
                json!({
                    "household_id": household,
                    "date": { "type": "string", "format": "date", "description": "Calendar date in Asia/Tokyo" },
                    "amount_yen": { "type": "integer", "minimum": 0 },
                    "merchant": { "type": "string", "minLength": 1, "maxLength": 200 },
                    "first": page_size,
                }),
                json!(["household_id", "date", "amount_yen", "merchant"]),
            ),
            Self::Pending => (
                json!({
                    "household_id": household, "first": page_size,
                    "after": { "type": "string", "format": "uuid" },
                    "filters": { "type": "object", "additionalProperties": false, "properties": {
                        "merchant": { "type": "string", "minLength": 1, "maxLength": 200 },
                        "source_kind": { "enum": ["receipt", "order", "email", "card", "bank"] },
                        "reason": { "enum": ["unknown_payer", "missing_burden", "needs_review", "no_items", "uncategorized_items"] },
                        "minimum_amount_yen": { "type": "integer" },
                        "maximum_amount_yen": { "type": "integer" }
                    } }
                }),
                json!(["household_id"]),
            ),
            Self::Settlement => (
                json!({
                    "household_id": household,
                    "period": { "type": "string", "pattern": "^[0-9]{4}-[0-9]{2}$" },
                }),
                json!(["household_id"]),
            ),
        };
        let mut schema = Map::from_iter([
            ("type".to_owned(), json!("object")),
            ("properties".to_owned(), properties),
            ("required".to_owned(), required),
            ("additionalProperties".to_owned(), json!(false)),
        ]);
        if matches!(self, Self::Purchase) {
            schema.insert(
                "oneOf".to_owned(),
                json!([
                    {"required":["purchase_id"]}, {"required":["idempotency_key"]}
                ]),
            );
        }
        schema
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextArguments {
    household_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PurchaseArguments {
    household_id: Uuid,
    purchase_id: Option<String>,
    idempotency_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArguments {
    household_id: Uuid,
    search: Option<String>,
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
    minimum_amount_yen: Option<i64>,
    maximum_amount_yen: Option<i64>,
    review_status: Option<ReviewStatus>,
    after: Option<String>,
    first: Option<u8>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ReviewStatus {
    Pending,
    Confirmed,
    Rejected,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageArguments {
    household_id: Uuid,
    after: Option<String>,
    first: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettlementArguments {
    household_id: Uuid,
    period: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemArguments {
    household_id: Uuid,
    name: String,
    after: Option<Uuid>,
    first: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DuplicateArguments {
    household_id: Uuid,
    date: chrono::NaiveDate,
    amount_yen: i64,
    merchant: String,
    first: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingArguments {
    household_id: Uuid,
    first: Option<u8>,
    after: Option<Uuid>,
    filters: Option<PendingFilters>,
}

const HOUSEHOLD_QUERY: &str = "query($id: ID!) {
    household(id: $id) {
        name
        members { id displayName role }
        accounts { id name kind poolId }
        pools { __typename id name fundingShares { memberId weight } }
        categories { id name parentId archived }
        defaultAllocation { poolId poolName weight }
    }
}";

const PURCHASE_FIELDS: &str = "fragment McpPurchase on Purchase {
    id householdId occurredAt datePrecision merchant origin hasEvidence sourceKinds
    totalYen currency status reviewStatus revision
    payer { kind memberId }
    items { id name amountYen categoryId quantity { numerator denominator unit }
            printedUnitPrice { amountYen basis { numerator denominator unit } }
            allocations { poolId poolName weight amountYen }
            memberAllocations { memberId weight amountYen } }
    paymentAllocations { paymentAccountId amountYen }
}";

const SEARCH_QUERY: &str = "query($filter: PurchaseFilter!, $after: String, $first: Int!) {
    purchases(filter: $filter, after: $after, first: $first) {
        totalCount
        pageInfo { hasNextPage endCursor }
        edges { node { ...McpPurchase } }
    }
}";

const DETAIL_QUERY: &str =
    "query($id: ID!) { node(id: $id) { ... on Purchase { ...McpPurchase } } }";

const OBSERVATIONS_QUERY: &str = "query($household: ID!, $after: String, $first: Int!) {
    unmatchedObservations(householdId: $household, state: UNMATCHED, after: $after, first: $first) {
        totalCount
        pageInfo { hasNextPage endCursor }
        edges { node { id documentId sourceReference sourceKind merchant occurredAt amountYen orderId transactionId } }
    }
}";

const SETTLEMENT_QUERY: &str = "query($household: ID!, $period: YearMonth!) {
    settlement(householdId: $household, period: $period) {
        __typename period lines { ...McpSettlementLine }
        ... on OpenSettlement {
           pendingPreview { lines { ...McpSettlementLine } differences { memberId amountDueDifferenceYen } }
        }
    }
}
fragment McpSettlementLine on SettlementLine {
    memberId memberName scheduledYen paidYen carryYen priorBalanceYen monthlyAdjustmentYen
    advanceCreditYen amountDueYen
    evidence { kind label sourceId purchaseId occurredAt amountYen }
}";

fn omit_empty_legacy_context(household: &mut Value) {
    if let Some(fields) = household.as_object_mut() {
        for key in ["accounts", "pools", "defaultAllocation"] {
            if fields
                .get(key)
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
            {
                fields.remove(key);
            }
        }
    }
}

pub(super) async fn execute(
    schema: &Schema,
    pool: &PgPool,
    households: &[HouseholdContext],
    parameters: ReadParameters,
    input: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input = Value::Object(input.unwrap_or_default());
    let household = |id| {
        households.iter().find(|entry| entry.household_id == id).ok_or_else(|| {
            ErrorData::invalid_params("household_id is not available to this user. Call get_household_context without arguments.", Some(json!({ "code": "HOUSEHOLD_UNAVAILABLE" })))
        })
    };

    let payload = match parameters {
        ReadParameters::Context => {
            let args: ContextArguments = arguments(input)?;
            let Some(id) = args.household_id else {
                return Ok(CallToolResult::structured(
                    json!({ "households": households }),
                ));
            };
            let entry = household(id)?;
            let data = query(
                schema,
                entry,
                HOUSEHOLD_QUERY,
                json!({ "id": encode_household_id(id).as_str() }),
            )
            .await?;
            if data["household"].is_null() {
                return Err(ErrorData::invalid_params(
                    "Household is not available",
                    None,
                ));
            }
            let context = store::context_settings(pool, entry).await?;
            let mut household = data["household"].clone();
            omit_empty_legacy_context(&mut household);
            json!({ "household_id": id, "household": household,
                    "viewer_role": context["viewer_role"],
                    "burden_defaults": context["burden_defaults"],
                    "payment_hints": context["payment_hints"] })
        }
        ReadParameters::Purchases => {
            let args: SearchArguments = arguments(input)?;
            if args
                .search
                .as_ref()
                .is_some_and(|value| value.chars().count() > 200)
                || args.from.zip(args.to).is_some_and(|(from, to)| from >= to)
                || args.minimum_amount_yen.is_some_and(|value| value < 0)
                || args.maximum_amount_yen.is_some_and(|value| value < 0)
                || args
                    .minimum_amount_yen
                    .zip(args.maximum_amount_yen)
                    .is_some_and(|(min, max)| min > max)
            {
                return Err(ErrorData::invalid_params(
                    "Check search length, date order, and non-negative minimum and maximum amounts.",
                    None,
                ));
            }
            let entry = household(args.household_id)?;
            let first = page_limit(args.first, args.after.as_deref())?;
            let data = query(
                schema,
                entry,
                &format!("{SEARCH_QUERY}\n{PURCHASE_FIELDS}"),
                json!({
                    "filter": {
                        "householdId": encode_household_id(args.household_id).as_str(),
                        "search": args.search,
                        "from": args.from.map(|date| date.to_rfc3339()),
                        "to": args.to.map(|date| date.to_rfc3339()),
                        "minimumAmount": args.minimum_amount_yen,
                        "maximumAmount": args.maximum_amount_yen,
                        "reviewStatus": args.review_status,
                    },
                    "after": args.after,
                    "first": first,
                }),
            )
            .await?;
            let mut result = data["purchases"].clone();
            if let Some(edges) = result["edges"].as_array_mut() {
                let ids = edges
                    .iter()
                    .filter_map(|edge| purchase_id(&edge["node"]))
                    .collect::<Vec<_>>();
                if !ids.is_empty() {
                    let context = store::purchase_context(pool, entry, &ids).await?;
                    for edge in edges {
                        if let Some(id) = purchase_id(&edge["node"]) {
                            attach_purchase_context(&mut edge["node"], &context[id.to_string()]);
                        }
                    }
                }
            }
            json!({ "purchases": result })
        }
        ReadParameters::Purchase => {
            let args: PurchaseArguments = arguments(input)?;
            let entry = household(args.household_id)?;
            let input_ids = (args.purchase_id.as_deref(), args.idempotency_key.as_deref());
            let requested_purchase_id = match input_ids {
                (Some(id), None) if !id.is_empty() && id.len() <= 100 => id,
                (None, Some(key)) if valid_purchase_registration_key(key) => {
                    let found = find_mcp_purchase_registration(
                        pool,
                        entry.household_id,
                        entry.actor_id,
                        key,
                    )
                    .await
                    .map_err(|_| {
                        ErrorData::internal_error(
                            "Purchase registration could not be checked.",
                            None,
                        )
                    })?;
                    return Ok(CallToolResult::structured(match found {
                        Some(id) => json!({
                            "registration_status": "committed",
                            "purchase_id": encode(NodeKind::Purchase, id).as_str(),
                        }),
                        None => json!({"registration_status": "not_found"}),
                    }));
                }
                _ => {
                    return Err(ErrorData::invalid_params(
                        "Supply exactly one valid purchase_id or idempotency_key.",
                        None,
                    ));
                }
            };
            let canonical_id = decode(requested_purchase_id, NodeKind::Purchase)
                .or_else(|_| Uuid::parse_str(requested_purchase_id))
                .map_err(|_| ErrorData::invalid_params("Use a valid purchase ID.", None))?;
            let data = query(
                schema,
                entry,
                &format!("{DETAIL_QUERY}\n{PURCHASE_FIELDS}"),
                json!({ "id": encode(NodeKind::Purchase, canonical_id).as_str() }),
            )
            .await?;
            if data["node"]["householdId"].as_str()
                != Some(encode_household_id(args.household_id).as_str())
            {
                return Err(ErrorData::invalid_params(
                    "Purchase is not available in this household.",
                    None,
                ));
            }
            let mut result = data["node"].clone();
            if let Some(id) = purchase_id(&result) {
                let context = store::purchase_context(pool, entry, &[id]).await?;
                attach_purchase_context(&mut result, &context[id.to_string()]);
            }
            json!({ "purchase": result })
        }
        ReadParameters::Observations => {
            let args: PageArguments = arguments(input)?;
            let entry = household(args.household_id)?;
            let first = page_limit(args.first, args.after.as_deref())?;
            let data = query(
                schema,
                entry,
                OBSERVATIONS_QUERY,
                json!({
                    "household": encode_household_id(args.household_id).as_str(),
                    "after": args.after,
                    "first": first,
                }),
            )
            .await?;
            json!({ "observations": data["unmatchedObservations"] })
        }
        ReadParameters::Items => {
            let args: ItemArguments = arguments(input)?;
            let entry = household(args.household_id)?;
            let name = search_term(&args.name)?;
            let first = i64::from(page_limit(args.first, None)?);
            store::items(pool, entry, name, args.after, first).await?
        }
        ReadParameters::DuplicateCandidates => {
            let args: DuplicateArguments = arguments(input)?;
            let entry = household(args.household_id)?;
            let merchant = search_term(&args.merchant)?;
            let first = i64::from(page_limit(args.first, None)?);
            if args.amount_yen < 0 {
                return Err(ErrorData::invalid_params(
                    "amount_yen must be non-negative.",
                    None,
                ));
            }
            store::duplicates(pool, entry, args.date, args.amount_yen, merchant, first).await?
        }
        ReadParameters::Pending => {
            let args: PendingArguments = arguments(input)?;
            let first = usize::from(page_limit(args.first, None)?);
            pending_review_reads::list_pending(
                pool,
                household(args.household_id)?,
                args.filters.unwrap_or_default(),
                first,
                args.after,
            )
            .await?
        }
        ReadParameters::Settlement => {
            let args: SettlementArguments = arguments(input)?;
            let entry = household(args.household_id)?;
            if args.period.as_ref().is_some_and(|period| {
                period.len() != 7
                    || chrono::NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d")
                        .is_err()
            }) {
                return Err(ErrorData::invalid_params(
                    "period must be a month in YYYY-MM format.",
                    None,
                ));
            }
            let current = pending_review_reads::get_settlement(pool, entry).await?;
            if let Some(period) = args.period {
                let data = query(
                    schema, entry, SETTLEMENT_QUERY,
                    json!({ "household": encode_household_id(args.household_id).as_str(), "period": period }),
                ).await?;
                json!({ "settlement": data["settlement"], "current_outstanding": current })
            } else {
                json!({ "current_outstanding": current })
            }
        }
    };
    Ok(CallToolResult::structured(payload))
}

fn purchase_id(node: &Value) -> Option<Uuid> {
    decode(node.get("id")?.as_str()?, NodeKind::Purchase).ok()
}

fn attach_purchase_context(purchase: &mut Value, context: &Value) {
    if let (Some(purchase), Some(context)) = (purchase.as_object_mut(), context.as_object()) {
        purchase.extend(
            context
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
}

fn search_term(value: &str) -> Result<&str, ErrorData> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 200 {
        return Err(ErrorData::invalid_params(
            "Use a search term between 1 and 200 characters.",
            None,
        ));
    }
    Ok(value)
}

fn arguments<T: serde::de::DeserializeOwned>(input: Value) -> Result<T, ErrorData> {
    serde_json::from_value(input).map_err(|_| {
        ErrorData::invalid_params("Arguments do not match this tool's input schema.", None)
    })
}

fn page_limit(first: Option<u8>, cursor: Option<&str>) -> Result<u8, ErrorData> {
    let first = first.unwrap_or(10);
    if !(1..=25).contains(&first) || cursor.is_some_and(|value| value.len() > 2048) {
        return Err(ErrorData::invalid_params(
            "Use first between 1 and 25 and an unchanged cursor from the previous result.",
            None,
        ));
    }
    Ok(first)
}

async fn query(
    schema: &Schema,
    household: &HouseholdContext,
    operation: &str,
    variables: Value,
) -> Result<Value, ErrorData> {
    let response = schema
        .execute(
            Request::new(operation)
                .variables(Variables::from_json(variables))
                .data(Actor(household.actor_id)),
        )
        .await;
    if !response.errors.is_empty() {
        tracing::warn!(errors = response.errors.len(), "MCP read operation failed");
        return Err(ErrorData::internal_error(
            "The requested data could not be loaded. Check the identifiers and filters.",
            None,
        ));
    }
    response
        .data
        .into_json()
        .map_err(|_| ErrorData::internal_error("The response could not be encoded.", None))
}
