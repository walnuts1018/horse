use async_graphql::{InputType, Request, ScalarType, Variables};
use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_domain::purchase_payer::PurchasePayer;
use bookkeeping_postgres::monthly_spending_query::validate_monthly_spending_period;
use cross_context_postgres::{
    create_purchase_workflow::find_mcp_purchase_registration,
    recorded_purchase_adjustment::read_recorded_purchase_baseline,
};
use horse_graphql_api::{
    Actor, Schema, encode_household_id,
    node_id::{NodeKind, decode, encode},
    policy_mutations::YearMonth,
    purchase_mutations::{PurchasePayerKind, SourceKind},
    purchases_query::PurchaseAmountTarget,
};
use horse_postgres_common::PgPool;
use rmcp::{ErrorData, model::CallToolResult};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{
    HouseholdContext,
    pending_purchase_tool::valid_purchase_registration_key,
    pending_review_reads::{self, PendingFilters},
    read_contract::{ResponseFormat, arguments, check_fields, input_error, use_alias},
};

use crate::{
    purchase_audit::{self, AuditError},
    purchase_duplicate_candidates,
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
    PurchaseAudit,
    MonthlySpending,
}

pub(super) const READ_TOOLS: [ReadTool; 10] = [
    ReadTool {
        name: "get_household_context",
        description: "List households visible to this user, or supply household_id for members, categories, burden defaults and their history, payment hints, and the current household_revision. The top-level members and household_revision come from the same snapshot and can be used with rename_household_member.",
        parameters: ReadParameters::Context,
    },
    ReadTool {
        name: purchase_audit::NAME,
        description: purchase_audit::DESCRIPTION,
        parameters: ReadParameters::PurchaseAudit,
    },
    ReadTool {
        name: "get_monthly_category_spending",
        description: "Read the same monthly category spending as Horse Web's analysis. Inclusive Tokyo months are at most 120 months apart. Returns net amounts, expenses and refunds in JPY by month and category. Defaults to confirmed records; set include_pending to also count unconfirmed purchases and report unconfirmed purchases that have no items.",
        parameters: ReadParameters::MonthlySpending,
    },
    ReadTool {
        name: "search_purchases",
        description: "Recommended: set response_format to snake_case. Filter purchases by query, reporting merchant, category, payer, burden member, source, or evidence. Use limit and the previous page_info.next_cursor as cursor with the same filters. The response includes purchases, total_count, and page_info. When effective_settlement is present, use its payer, total_yen and member_amounts; item allocations and top-level payer/total remain the original record.",
        parameters: ReadParameters::Purchases,
    },
    ReadTool {
        name: "get_purchase",
        description: "Recommended: set response_format to snake_case to read a purchase by purchase_id. Set include_memo:true to read its own memo and revision, not evidence memos. When effective_settlement is present, use its payer, total_yen and member_amounts; item allocations and top-level payer/total remain the original record. Set include_adjustment_baseline:true to also get the adjustment input baseline. You can also recover the ID of your own MCP purchase by the original idempotency_key after an ambiguous failure. A not_found registration does not prove the original request is no longer in progress.",
        parameters: ReadParameters::Purchase,
    },
    ReadTool {
        name: "list_unmatched_observations",
        description: "List statement or receipt observations not yet matched in a household visible to this user, with pagination.",
        parameters: ReadParameters::Observations,
    },
    ReadTool {
        name: "get_settlement",
        description: "Read current unsettled balances, confirmed and pending effects, and amounts without an identified payer. Use shared_deposit_guidance for the default deposit plan when available; payment_guidance retains the existing personal transfer information. Includes up to 25 recent shared deposits with notes. Optionally return a monthly view.",
        parameters: ReadParameters::Settlement,
    },
    ReadTool {
        name: "search_items",
        description: "Recommended: set response_format to snake_case. Search for a literal, case-insensitive item name using query. Set limit and pass page_info.next_cursor unchanged as cursor.",
        parameters: ReadParameters::Items,
    },
    ReadTool {
        name: "find_duplicate_candidates",
        description: "Always call before writing. Compare existing purchases and observations by local date, JPY amount, and merchant; inspect their evidence and decide whether to link or create. Results do not determine duplicates.",
        parameters: ReadParameters::DuplicateCandidates,
    },
    ReadTool {
        name: "list_pending_reviews",
        description: "Recommended: set response_format to snake_case. Filter pending purchases with filters, and paginate using limit and page_info.next_cursor as cursor. Total count, amount and unsettled impact cover all matches.",
        parameters: ReadParameters::Pending,
    },
];

impl ReadParameters {
    pub(super) fn input_schema(self) -> Map<String, Value> {
        let household = json!({ "type": "string", "format": "uuid" });
        let cursor = json!({ "type": "string", "maxLength": 2048 });
        let page_size = json!({ "type": "integer", "minimum": 1, "maximum": 25, "default": 10 });
        let uuid_cursor = json!({"type":"string","format":"uuid"});
        let response_format = json!({"type":"string","enum":["snake_case","legacy"],"default":"legacy",
            "description":"Recommended: snake_case for consistent MCP keys and page_info. Omit only to keep the previous response shape."});
        let (properties, required) = match self {
            Self::Context => (json!({ "household_id": household }), json!([])),
            Self::Purchases => (
                json!({
                    "household_id": household,
                    "query": { "type": "string", "maxLength": 200 },
                    "reporting_merchant": { "type": "string", "maxLength": 200, "description": "Exact reporting name from get_merchant_spending. Use the same month's from/to and spending_scope to match the breakdown." },
                    "search": { "type": "string", "maxLength": 200, "deprecated": true, "description": "Use query instead." },
                    "from": { "type": "string", "format": "date-time" },
                    "to": { "type": "string", "format": "date-time" },
                    "minimum_amount_yen": { "type": "integer", "minimum": 0 },
                    "maximum_amount_yen": { "type": "integer", "minimum": 0 },
                    "amount_target": { "type": "string", "enum": ["PURCHASE", "EFFECTIVE_PURCHASE"], "default": "PURCHASE", "description": "Basis for minimum_amount_yen and maximum_amount_yen. PURCHASE sums active items without whole-purchase adjustments; EFFECTIVE_PURCHASE uses the adjusted purchase amount shown in the Web ledger." },
                    "review_status": { "type": "string", "enum": ["PENDING", "CONFIRMED", "REJECTED"] },
                    "spending_scope": { "type": "string", "enum": ["CONFIRMED", "INCLUDING_PENDING"], "description": "Match Web spending eligibility. For a merchant breakdown, use CONFIRMED unless include_pending was true." },
                    "category_id": {"type":"string","maxLength":100,"description":"A category ID from get_household_context. Do not set uncategorized to true with this field."},
                    "uncategorized": {"type":"boolean","description":"Match purchases with at least one uncategorized item, as in the Web ledger."},
                    "payer_kind": {"type":"string","enum":["MEMBER","SHARED","UNKNOWN"],"description":"Filter by the original payer kind, before recorded adjustments. With MEMBER, supply payer_member_id. SHARED and UNKNOWN do not accept a member."},
                    "payer_member_id": {"type":"string","maxLength":100,"description":"Original payer's member ID from get_household_context, before recorded adjustments. You can omit payer_kind when selecting a member."},
                    "allocation_member_id": {"type":"string","maxLength":100,"description":"Member ID from get_household_context for the original item burden, before recorded adjustments and independent of the payer."},
                    "source_kind": {"type":"string","enum":["receipt","order","email","card","bank"],"description":"Type of the linked evidence source."},
                    "has_evidence": {"type":"boolean","description":"True requires linked evidence; false requires none. Omit for either."},
                    "cursor": cursor,
                    "limit": page_size,
                    "after": deprecated(cursor, "Use cursor instead."),
                    "first": deprecated(page_size, "Use limit instead."),
                    "response_format": response_format,
                }),
                json!(["household_id"]),
            ),
            Self::Purchase => (
                json!({
                    "household_id": household,
                    "response_format": response_format,
                    "purchase_id": { "type": "string", "maxLength": 100, "description": "Purchase ID returned by create_purchase or search_purchases. Do not supply idempotency_key as well." },
                    "include_memo": {"type":"boolean","default":false,"description":"Include the purchase's own memo and revision. Requires purchase_id."},
                    "include_adjustment_baseline": {"type":"boolean","default":false,"description":"For a confirmed purchase, include the current total, payer and member burden after prior adjustments. Requires purchase_id."},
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
                    "query": { "type": "string", "minLength": 1, "maxLength": 200 },
                    "name": { "type": "string", "minLength": 1, "maxLength": 200, "deprecated": true, "description": "Use query instead." },
                    "cursor": uuid_cursor,
                    "limit": page_size,
                    "after": deprecated(uuid_cursor, "Use cursor instead."),
                    "first": deprecated(page_size, "Use limit instead."),
                    "response_format": response_format,
                }),
                json!(["household_id"]),
            ),
            Self::DuplicateCandidates => (
                json!({
                    "household_id": household,
                    "date": { "type": "string", "format": "date", "description": "Calendar date in Asia/Tokyo" },
                    "amount_yen": { "type": "integer", "minimum": 0, "maximum": bookkeeping_domain::MAX_YEN },
                    "merchant": { "type": "string", "minLength": 1, "maxLength": 200 },
                    "first": page_size,
                }),
                json!(["household_id", "date", "amount_yen", "merchant"]),
            ),
            Self::Pending => (
                json!({
                    "household_id": household,
                    "cursor": uuid_cursor,
                    "limit": page_size,
                    "after": deprecated(uuid_cursor, "Use cursor instead."),
                    "first": deprecated(page_size, "Use limit instead."),
                    "response_format": response_format,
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
            Self::PurchaseAudit => (
                json!({
                    "household_id": household,
                    "from": {"type": "string", "format": "date"},
                    "through": {"type": "string", "format": "date"},
                    "include_pending": {"type": "boolean", "default": false},
                }),
                json!(["household_id", "from", "through"]),
            ),
            Self::MonthlySpending => (
                json!({
                    "household_id": household,
                    "from_month": {"type": "string", "pattern": "^[0-9]{4}-(0[1-9]|1[0-2])$"},
                    "to_month": {"type": "string", "pattern": "^[0-9]{4}-(0[1-9]|1[0-2])$"},
                    "include_pending": {"type": "boolean", "default": false},
                }),
                json!(["household_id", "from_month", "to_month"]),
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
        if matches!(self, Self::Items) {
            schema.insert(
                "oneOf".to_owned(),
                json!([{"required":["query"]}, {"required":["name"]}]),
            );
        }
        let mut excludes = Vec::new();
        if matches!(self, Self::Purchases | Self::Items | Self::Pending) {
            excludes.push(json!({"not":{"required":["limit","first"]}}));
            excludes.push(json!({"not":{"required":["cursor","after"]}}));
        }
        if matches!(self, Self::Purchases) {
            excludes.push(json!({"not":{"required":["query","search"]}}));
        }
        if !excludes.is_empty() {
            schema.insert("allOf".to_owned(), json!(excludes));
        }
        schema
    }
}

fn deprecated(mut field: Value, hint: &'static str) -> Value {
    field["deprecated"] = json!(true);
    field["description"] = json!(hint);
    field
}

fn prepared_arguments(
    parameters: ReadParameters,
    mut input: Map<String, Value>,
    schema: &Value,
) -> Result<Value, ErrorData> {
    let hint = match parameters {
        ReadParameters::Purchases | ReadParameters::Items => {
            "Use query for text, limit for page size, and cursor for the previous page's next_cursor."
        }
        ReadParameters::Pending => {
            "Use filters for search conditions, limit for page size, and cursor for the previous page's next_cursor."
        }
        ReadParameters::Purchase => {
            "Use purchase_id or idempotency_key, with optional response_format."
        }
        _ => "Use only fields shown in the tool schema.",
    };
    match parameters {
        ReadParameters::Purchases => {
            use_alias(&mut input, "query", "search", "Use query without search.")?
        }
        ReadParameters::Items => {
            use_alias(&mut input, "query", "name", "Use query without name.")?;
            if !input.contains_key("query") {
                return Err(input_error(
                    "query",
                    "required",
                    "Provide an item name as query.",
                ));
            }
        }
        _ => {}
    }
    if matches!(
        parameters,
        ReadParameters::Purchases | ReadParameters::Items | ReadParameters::Pending
    ) {
        use_alias(&mut input, "limit", "first", "Use limit without first.")?;
        use_alias(&mut input, "cursor", "after", "Use cursor without after.")?;
    }
    check_fields(&input, schema, "", hint)?;
    Ok(Value::Object(input))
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
    #[serde(default)]
    include_memo: bool,
    #[serde(default)]
    include_adjustment_baseline: bool,
    #[serde(default)]
    response_format: ResponseFormat,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArguments {
    household_id: Uuid,
    query: Option<String>,
    reporting_merchant: Option<String>,
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
    minimum_amount_yen: Option<i64>,
    maximum_amount_yen: Option<i64>,
    amount_target: Option<String>,
    review_status: Option<ReviewStatus>,
    spending_scope: Option<SpendingScope>,
    category_id: Option<String>,
    uncategorized: Option<bool>,
    payer_kind: Option<String>,
    payer_member_id: Option<String>,
    allocation_member_id: Option<String>,
    source_kind: Option<String>,
    has_evidence: Option<bool>,
    cursor: Option<String>,
    limit: Option<i64>,
    #[serde(default)]
    response_format: ResponseFormat,
}

impl SearchArguments {
    fn purchase_filter(&self) -> Result<Value, ErrorData> {
        let category_id = search_node_id(
            self.category_id.as_deref(),
            "category_id",
            NodeKind::Category,
        )?;
        if category_id.is_some() && self.uncategorized == Some(true) {
            return Err(input_error(
                "uncategorized",
                "conflicting_arguments",
                "Choose a category_id or set uncategorized to true, not both.",
            ));
        }
        let payer_kind = self
            .payer_kind
            .as_deref()
            .map(|value| {
                PurchasePayerKind::parse(Some(async_graphql::Value::String(
                    value.to_ascii_uppercase(),
                )))
                .map_err(|_| {
                    input_error(
                        "payer_kind",
                        "invalid_type_or_format",
                        "Use MEMBER, SHARED, or UNKNOWN.",
                    )
                })
            })
            .transpose()?;
        let payer_member_id = search_node_id(
            self.payer_member_id.as_deref(),
            "payer_member_id",
            NodeKind::Member,
        )?;
        match (payer_kind, payer_member_id.is_some()) {
            (Some(PurchasePayerKind::Member), false) => {
                return Err(input_error(
                    "payer_member_id",
                    "required",
                    "Provide a member ID when payer_kind is MEMBER.",
                ));
            }
            (Some(PurchasePayerKind::Shared | PurchasePayerKind::Unknown), true) => {
                return Err(input_error(
                    "payer_member_id",
                    "conflicting_arguments",
                    "Omit payer_member_id when payer_kind is SHARED or UNKNOWN.",
                ));
            }
            _ => {}
        }
        let allocation_member_id = search_node_id(
            self.allocation_member_id.as_deref(),
            "allocation_member_id",
            NodeKind::Member,
        )?;
        let source_kind = self
            .source_kind
            .as_deref()
            .map(|value| {
                SourceKind::try_from(value)
                    .map(|kind| kind.to_value())
                    .map_err(|_| {
                        input_error(
                            "source_kind",
                            "invalid_type_or_format",
                            "Use receipt, order, email, card, or bank.",
                        )
                    })
            })
            .transpose()?;
        let amount_target = self
            .amount_target
            .as_deref()
            .map(|value| {
                PurchaseAmountTarget::parse(Some(async_graphql::Value::String(
                    value.to_ascii_uppercase(),
                )))
                .ok()
                .filter(|target| *target != PurchaseAmountTarget::Item)
                .map(|target| target.to_value())
                .ok_or_else(|| {
                    input_error(
                        "amount_target",
                        "invalid_type_or_format",
                        "Use PURCHASE or EFFECTIVE_PURCHASE.",
                    )
                })
            })
            .transpose()?;
        Ok(json!({
            "householdId": encode_household_id(self.household_id).as_str(),
            "search": self.query,
            "reportingMerchant": self.reporting_merchant,
            "from": self.from.map(|date| date.to_rfc3339()),
            "to": self.to.map(|date| date.to_rfc3339()),
            "minimumAmount": self.minimum_amount_yen,
            "maximumAmount": self.maximum_amount_yen,
            "amountTarget": amount_target,
            "reviewStatus": self.review_status,
            "spendingScope": self.spending_scope,
            "categoryId": category_id,
            "uncategorized": self.uncategorized,
            "payerKind": payer_kind,
            "payerMemberId": payer_member_id,
            "allocationMemberId": allocation_member_id,
            "sourceKind": source_kind,
            "hasEvidence": self.has_evidence,
        }))
    }
}

fn search_node_id(
    input: Option<&str>,
    field: &'static str,
    kind: NodeKind,
) -> Result<Option<async_graphql::ID>, ErrorData> {
    input
        .map(|value| {
            decode(value, kind)
                .ok()
                .or_else(|| Uuid::parse_str(value).ok())
                .map(|id| encode(kind, id))
                .ok_or_else(|| {
                    input_error(
                        field,
                        "invalid_id",
                        "Use the corresponding ID from get_household_context.",
                    )
                })
        })
        .transpose()
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ReviewStatus {
    Pending,
    Confirmed,
    Rejected,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum SpendingScope {
    Confirmed,
    IncludingPending,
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
struct MonthlySpendingArguments {
    household_id: Uuid,
    #[serde(deserialize_with = "deserialize_month")]
    from_month: String,
    #[serde(deserialize_with = "deserialize_month")]
    to_month: String,
    #[serde(default)]
    include_pending: bool,
}

fn deserialize_month<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let month = String::deserialize(d)?;
    <YearMonth as ScalarType>::parse(async_graphql::Value::from(month.as_str()))
        .map_err(|_| serde::de::Error::custom("Use YYYY-MM."))?;
    Ok(month)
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
    query: String,
    cursor: Option<Uuid>,
    limit: Option<i64>,
    #[serde(default)]
    response_format: ResponseFormat,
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
    limit: Option<i64>,
    cursor: Option<Uuid>,
    filters: Option<PendingFilters>,
    #[serde(default)]
    response_format: ResponseFormat,
}

const HOUSEHOLD_QUERY: &str = "query($id: ID!) {
    household(id: $id) {
        name
        members { id displayName role loginLinked }
        accounts { id name kind poolId }
        pools { __typename id name fundingShares { memberId weight } }
        categories { id name archived }
        defaultAllocation { poolId poolName weight }
    }
}";

const PURCHASE_FIELDS: &str = "fragment McpPurchase on Purchase {
    id householdId occurredAt datePrecision merchant origin hasEvidence sourceKinds
    totalYen currency status reviewStatus revision
    payer { kind memberId }
    effectiveSettlement { payer { kind memberId } totalYen memberAmounts { memberId amountYen } }
    items { id name amountYen categoryId quantity { numerator denominator unit }
            printedUnitPrice { amountYen basis { numerator denominator unit } }
            allocations { poolId poolName weight amountYen }
            memberAllocations { memberId weight amountYen } }
    paymentAllocations { paymentAccountId amountYen }
    recordedAdjustments { cancelledItemId }
}";

const SEARCH_QUERY: &str = "query($filter: PurchaseFilter!, $after: String, $first: Int!) {
    purchases(filter: $filter, after: $after, first: $first) {
        totalCount
        pageInfo { hasNextPage endCursor }
        edges { node { ...McpPurchase } }
    }
}";

const DETAIL_QUERY: &str = "query($id: ID!) {
    node(id: $id) {
        ... on Purchase {
            ...McpPurchase
            recordedAdjustments { id occurredAt amountDeltaYen reason }
        }
    }
}";

const OBSERVATIONS_QUERY: &str = "query($household: ID!, $after: String, $first: Int!) {
    unmatchedObservations(householdId: $household, state: UNMATCHED, after: $after, first: $first) {
        totalCount
        pageInfo { hasNextPage endCursor }
        edges { node { id documentId sourceReference sourceKind merchant occurredAt occurredOn reportedAmountYen amountYen orderId transactionId } }
    }
}";

const MONTHLY_SPENDING_QUERY: &str = "
query($household: ID!, $from: YearMonth!, $to: YearMonth!, $includePending: Boolean!) {
  category_spending: monthlyCategorySpending(householdId: $household, from: $from, to: $to, includePending: $includePending) {
    month: period
    category_id: categoryId
    category_name: categoryName
    amount_yen: amountYen
    expense_yen: expenseYen
    refund_yen: refundYen
  }
  pending_coverage: monthlySpendingCoverage(householdId: $household, from: $from, to: $to) @include(if: $includePending) {
    month: period
    pending_without_items_count: pendingWithoutItemsCount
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
    let input_schema = Value::Object(parameters.input_schema());
    let input = prepared_arguments(parameters, input.unwrap_or_default(), &input_schema)?;
    let household = |id| {
        households.iter().find(|entry| entry.household_id == id).ok_or_else(|| {
            ErrorData::invalid_params("household_id is not available to this user. Call get_household_context without arguments.", Some(json!({ "code": "HOUSEHOLD_UNAVAILABLE" })))
        })
    };

    let payload = match parameters {
        ReadParameters::Context => {
            let args: ContextArguments = arguments(input, &input_schema)?;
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
            if context["household_revision"].is_null() {
                return Err(ErrorData::invalid_params(
                    "Household is not available",
                    None,
                ));
            }
            household["name"] = context["household_name"].clone();
            if let Some(members) = context["members"].as_array() {
                household["members"] = json!(
                    members
                        .iter()
                        .map(|member| json!({
                            "id": member["member_id"],
                            "displayName": member["display_name"],
                            "role": member["role"],
                            "loginLinked": member["login_linked"],
                        }))
                        .collect::<Vec<_>>()
                );
            }
            omit_empty_legacy_context(&mut household);
            json!({ "household_id": id, "household": household,
                    "household_revision": context["household_revision"],
                    "members": context["members"],
                    "viewer_role": context["viewer_role"],
                    "burden_defaults": context["burden_defaults"],
                    "payment_hints": context["payment_hints"] })
        }
        ReadParameters::Purchases => {
            let args: SearchArguments = arguments(input, &input_schema)?;
            if args
                .query
                .as_ref()
                .is_some_and(|value| value.chars().count() > 200)
            {
                return Err(input_error(
                    "query",
                    "out_of_range",
                    "Use at most 200 characters.",
                ));
            }
            if args
                .reporting_merchant
                .as_ref()
                .is_some_and(|value| value.chars().count() > 200)
            {
                return Err(input_error(
                    "reporting_merchant",
                    "out_of_range",
                    "Use at most 200 characters.",
                ));
            }
            if args.from.zip(args.to).is_some_and(|(from, to)| from >= to) {
                return Err(input_error(
                    "to",
                    "out_of_order",
                    "Use a time later than from.",
                ));
            }
            validate_amount(args.minimum_amount_yen, args.maximum_amount_yen, false)?;
            let filter = args.purchase_filter()?;
            let entry = household(args.household_id)?;
            let first = read_page_limit(args.limit, args.cursor.as_deref())?;
            if args
                .cursor
                .as_deref()
                .is_some_and(|value| !horse_graphql_api::purchases_query::is_purchase_cursor(value))
            {
                return Err(input_error(
                    "cursor",
                    "invalid_cursor",
                    "Use the cursor from the same search.",
                ));
            }
            let data = query(
                schema,
                entry,
                &format!("{SEARCH_QUERY}\n{PURCHASE_FIELDS}"),
                json!({
                    "filter": filter,
                    "after": args.cursor,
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
            args.response_format.purchases(result)?
        }
        ReadParameters::Purchase => {
            let args: PurchaseArguments = arguments(input, &input_schema)?;
            let entry = household(args.household_id)?;
            if args.include_memo && args.purchase_id.is_none() {
                return Err(input_error(
                    "include_memo",
                    "requires_purchase_id",
                    "Provide purchase_id to read the purchase memo.",
                ));
            }
            if args.include_adjustment_baseline && args.purchase_id.is_none() {
                return Err(input_error(
                    "include_adjustment_baseline",
                    "requires_purchase_id",
                    "Provide purchase_id to read the effective adjustment baseline.",
                ));
            }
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
            let merged_into = cross_context_postgres::purchase_merge::merged_into(
                pool,
                entry.household_id,
                entry.actor_id,
                canonical_id,
            )
            .await
            .map_err(super::purchase_merge_tools::tool_error)?;
            let visible_id = merged_into.unwrap_or(canonical_id);
            let data = query(
                schema,
                entry,
                &format!("{DETAIL_QUERY}\n{PURCHASE_FIELDS}"),
                json!({ "id": encode(NodeKind::Purchase, visible_id).as_str() }),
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
            let revision = result["revision"].as_i64();
            let mut response = args.response_format.purchase(result)?;
            if args.include_adjustment_baseline {
                response["adjustment_baseline"] =
                    adjustment_baseline(pool, entry.actor_id, visible_id, revision).await?;
            }
            if args.include_memo {
                response["purchase_memo"] = crate::purchase_memo::mcp_read(
                    pool,
                    visible_id,
                    entry.actor_id,
                    entry.household_id,
                )
                .await?;
            }
            if let Some(destination) = merged_into {
                response["merged_from"] = json!(encode(NodeKind::Purchase, canonical_id).as_str());
                response["merged_into"] = json!(encode(NodeKind::Purchase, destination).as_str());
            }
            response
        }
        ReadParameters::Observations => {
            let args: PageArguments = arguments(input, &input_schema)?;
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
            let args: ItemArguments = arguments(input, &input_schema)?;
            let entry = household(args.household_id)?;
            let name = args.query.trim();
            if name.is_empty() || name.chars().count() > 200 {
                return Err(input_error(
                    "query",
                    "out_of_range",
                    "Use an item name between 1 and 200 characters.",
                ));
            }
            let first = i64::from(read_page_limit(args.limit, None)?);
            args.response_format.page(
                store::items(pool, entry, name, args.cursor, first).await?,
                "has_next_page",
            )?
        }
        ReadParameters::DuplicateCandidates => {
            let args: DuplicateArguments = arguments(input, &input_schema)?;
            let entry = household(args.household_id)?;
            let first = i64::from(page_limit(args.first, None)?);
            let input = purchase_duplicate_candidates::Search::new(
                args.date,
                args.amount_yen,
                &args.merchant,
                first,
            )
            .map_err(|error| match error {
                purchase_duplicate_candidates::Invalid::Merchant => input_error(
                    "merchant",
                    "out_of_range",
                    "Use a shop name between 1 and 200 characters.",
                ),
                purchase_duplicate_candidates::Invalid::Amount => input_error(
                    "amount_yen",
                    "out_of_range",
                    "Use a non-negative amount within Horse's supported range.",
                ),
            })?;
            let mut conn = pool.get().await.map_err(store::query_error)?;
            purchase_duplicate_candidates::execute(
                &mut conn,
                entry.household_id,
                entry.actor_id,
                input,
            )
            .await
            .map_err(store::query_error)?
        }
        ReadParameters::Pending => {
            let args: PendingArguments = arguments(input, &input_schema)?;
            let first = usize::from(read_page_limit(args.limit, None)?);
            let filters = args.filters.unwrap_or_default();
            if filters
                .merchant
                .as_ref()
                .is_some_and(|name| name.is_empty() || name.chars().count() > 200)
            {
                return Err(input_error(
                    "filters.merchant",
                    "out_of_range",
                    "Use a shop name between 1 and 200 characters.",
                ));
            }
            validate_amount(filters.minimum_amount_yen, filters.maximum_amount_yen, true)?;
            args.response_format.page(
                pending_review_reads::list_pending(
                    pool,
                    household(args.household_id)?,
                    filters,
                    first,
                    args.cursor,
                )
                .await?,
                "has_more",
            )?
        }
        ReadParameters::PurchaseAudit => {
            let args: purchase_audit::Input = arguments(input, &input_schema)?;
            purchase_audit::execute(pool, household(args.household_id)?.actor_id, args)
                .await
                .map_err(|error| match error {
                    AuditError::Invalid {
                        field,
                        code,
                        message,
                    } => input_error(field, code, message),
                    AuditError::HouseholdUnavailable => ErrorData::invalid_params(
                        "Household is not available to this user.",
                        Some(json!({"code": "HOUSEHOLD_UNAVAILABLE"})),
                    ),
                    AuditError::Internal => ErrorData::internal_error(
                        "Unable to calculate purchase audit totals.",
                        None,
                    ),
                })?
        }
        ReadParameters::MonthlySpending => {
            let args: MonthlySpendingArguments = arguments(input, &input_schema)?;
            validate_monthly_spending_period(&args.from_month, &args.to_month).map_err(|_| {
                input_error(
                    "to_month",
                    "invalid_range",
                    "Use a month at or after from_month and at most 120 months later.",
                )
            })?;
            let entry = household(args.household_id)?;
            let mut report = query(
                schema,
                entry,
                MONTHLY_SPENDING_QUERY,
                json!({
                    "household": encode_household_id(args.household_id).as_str(),
                    "from": args.from_month,
                    "to": args.to_month,
                    "includePending": args.include_pending,
                }),
            )
            .await?;
            report["household_id"] = json!(args.household_id);
            report["from_month"] = json!(args.from_month);
            report["to_month"] = json!(args.to_month);
            report["include_pending"] = json!(args.include_pending);
            report
        }
        ReadParameters::Settlement => {
            let args: SettlementArguments = arguments(input, &input_schema)?;
            let entry = household(args.household_id)?;
            if args.period.as_ref().is_some_and(|period| {
                period.len() != 7
                    || chrono::NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d")
                        .is_err()
            }) {
                return Err(input_error(
                    "period",
                    "invalid_type_or_format",
                    "Use an existing month in YYYY-MM format.",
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

fn read_page_limit(limit: Option<i64>, cursor: Option<&str>) -> Result<u8, ErrorData> {
    let limit = limit.unwrap_or(10);
    if !(1..=25).contains(&limit) {
        return Err(input_error(
            "limit",
            "out_of_range",
            "Use a page size between 1 and 25.",
        ));
    }
    if cursor.is_some_and(|value| value.is_empty() || value.len() > 2048) {
        return Err(input_error(
            "cursor",
            "invalid_cursor",
            "Use the cursor from the preceding page.",
        ));
    }
    u8::try_from(limit)
        .map_err(|_| input_error("limit", "out_of_range", "Use a page size between 1 and 25."))
}

fn validate_amount(min: Option<i64>, max: Option<i64>, pending: bool) -> Result<(), ErrorData> {
    if !pending && min.is_some_and(|value| value < 0) {
        return Err(input_error(
            "minimum_amount_yen",
            "out_of_range",
            "Use a non-negative amount.",
        ));
    }
    if !pending && max.is_some_and(|value| value < 0) {
        return Err(input_error(
            "maximum_amount_yen",
            "out_of_range",
            "Use a non-negative amount.",
        ));
    }
    if min.zip(max).is_some_and(|(min, max)| min > max) {
        let field = if pending {
            "filters.maximum_amount_yen"
        } else {
            "maximum_amount_yen"
        };
        return Err(input_error(
            field,
            "out_of_order",
            "Use an amount at least as large as the minimum.",
        ));
    }
    Ok(())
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

async fn adjustment_baseline(
    pool: &PgPool,
    actor: Uuid,
    purchase: Uuid,
    revision: Option<i64>,
) -> Result<Value, ErrorData> {
    let row = read_recorded_purchase_baseline(pool, actor, purchase)
        .await
        .map_err(|error| match error {
            WorkflowFailure::Infrastructure(_) => {
                ErrorData::internal_error("The effective adjustment baseline could not be loaded.", None)
            }
            _ => input_error(
                "include_adjustment_baseline",
                "no_adjustment_baseline",
                "Only supported confirmed purchases with a known payer have an adjustment baseline.",
            ),
        })?;
    if revision != Some(row.revision) {
        return Err(input_error(
            "purchase_id",
            "stale",
            "The purchase has changed. Reload it before proposing an adjustment.",
        ));
    }
    let payer = match row.payer {
        PurchasePayer::Member(id) => {
            json!({"kind":"member","member_id":encode(NodeKind::Member, id).as_str()})
        }
        PurchasePayer::Shared => json!({"kind":"shared"}),
        PurchasePayer::Unknown => json!({"kind":"unknown"}),
    };
    Ok(json!({
        "revision": row.revision,
        "total_yen": row.total_yen,
        "payer": payer,
        "member_amounts": row.member_amounts.into_iter().map(|(id, amount)| json!({
            "member_id": encode(NodeKind::Member, id).as_str(),
            "amount_yen": amount,
        })).collect::<Vec<_>>(),
    }))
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

#[cfg(test)]
#[path = "mcp_monthly_spending_db_test.rs"]
mod monthly_spending_db_test;

#[cfg(test)]
#[path = "mcp_purchase_search_db_test.rs"]
mod purchase_search_db_test;

#[cfg(test)]
mod read_contract_tests {
    use super::*;

    const HOUSEHOLD: &str = "01933452-0b05-7613-96d8-7ab289000003";
    const CURSOR: &str = "01933452-0b05-7613-96d8-7ab289000004";

    fn parse<T: serde::de::DeserializeOwned>(
        parameters: ReadParameters,
        input: Value,
    ) -> Result<T, ErrorData> {
        let schema = Value::Object(parameters.input_schema());
        let input = prepared_arguments(parameters, input.as_object().unwrap().clone(), &schema)?;
        arguments(input, &schema)
    }

    #[test]
    fn old_and_recommended_fields_keep_identical_search_arguments() {
        let legacy: ItemArguments = parse(
            ReadParameters::Items,
            json!({
                "household_id":HOUSEHOLD,"name":"牛乳","first":2,"after":CURSOR
            }),
        )
        .unwrap();
        let canonical: ItemArguments = parse(ReadParameters::Items, json!({
            "household_id":HOUSEHOLD,"query":"牛乳","limit":2,"cursor":CURSOR,"response_format":"snake_case"
        })).unwrap();
        assert_eq!(legacy.query, canonical.query);
        assert_eq!(legacy.limit, canonical.limit);
        assert_eq!(legacy.cursor, canonical.cursor);
        assert!(matches!(legacy.response_format, ResponseFormat::Legacy));
        assert!(matches!(
            canonical.response_format,
            ResponseFormat::SnakeCase
        ));

        let purchase: SearchArguments = parse(
            ReadParameters::Purchases,
            json!({
                "household_id":HOUSEHOLD,"search":"牛乳","first":2,"after":"existing-opaque-cursor"
            }),
        )
        .unwrap();
        assert_eq!(purchase.query.as_deref(), Some("牛乳"));
        assert_eq!(purchase.cursor.as_deref(), Some("existing-opaque-cursor"));

        let pending: PendingArguments = parse(ReadParameters::Pending, json!({
            "household_id":HOUSEHOLD,"first":2,"after":CURSOR,"filters":{"reason":"uncategorized_items"}
        })).unwrap();
        assert_eq!(pending.cursor, canonical.cursor);
        assert_eq!(pending.limit, canonical.limit);
        assert!(pending.filters.unwrap().reason.is_some());
    }

    #[test]
    fn errors_reference_known_fields_without_echoing_values_or_unknown_keys() {
        let secret = "mock-session-credential-do-not-include";
        let Err(error) = parse::<PendingArguments>(
            ReadParameters::Pending,
            json!({
                "household_id":HOUSEHOLD,"filters":{"reason":secret}
            }),
        ) else {
            panic!("invalid filter was accepted")
        };
        assert_eq!(error.data.as_ref().unwrap()["field"], "filters.reason");
        assert!(!serde_json::to_string(&error).unwrap().contains(secret));

        let Err(error) = parse::<ItemArguments>(
            ReadParameters::Items,
            json!({
                "household_id":HOUSEHOLD,"query":"牛乳",(secret):secret
            }),
        ) else {
            panic!("extra key was accepted")
        };
        assert_eq!(error.data.as_ref().unwrap()["field"], "arguments");
        assert!(error.message.contains("Use query"));
        assert!(!serde_json::to_string(&error).unwrap().contains(secret));

        let Err(error) = parse::<ItemArguments>(
            ReadParameters::Items,
            json!({
                "household_id":HOUSEHOLD,"query":secret,"name":"牛乳"
            }),
        ) else {
            panic!("both aliases were accepted")
        };
        assert_eq!(error.data.as_ref().unwrap()["field"], "query");
        assert!(!serde_json::to_string(&error).unwrap().contains(secret));

        let Err(error) = parse::<SearchArguments>(
            ReadParameters::Purchases,
            json!({
                "household_id":HOUSEHOLD,"first":secret
            }),
        ) else {
            panic!("invalid limit was accepted")
        };
        assert_eq!(error.data.as_ref().unwrap()["field"], "limit");
        assert!(!serde_json::to_string(&error).unwrap().contains(secret));
    }
}
