use async_graphql::{Request, Variables};
use catalog_postgres::{category::CategoryWorkflowError, category_color};
use chrono::{DateTime, NaiveDate, Utc};
use diesel::{ExpressionMethods, QueryDsl, dsl::exists};
use diesel_async::RunQueryDsl;
use horse_graphql_api::{
    Actor, Schema, encode_household_id,
    node_id::{NodeKind, decode, encode},
};
use horse_postgres_common::{PgPool, schema::public::categories};
use household_application::membership::{
    HouseholdMembershipHandler, MembershipError, MembershipHandlerError, RenameHouseholdCommand,
    RenameHouseholdMemberCommand,
};
use household_postgres::{
    household_membership::PostgresHouseholdMembership,
    member_allocation::{
        MemberAllocationError, get_member_allocation_defaults, scheduled_revisions,
    },
};
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, sync::Arc};
use uuid::Uuid;

use super::HouseholdContext;
use crate::{category_colors, member_allocation_schedule};

#[derive(Clone, Copy)]
pub(super) enum ManagementTool {
    Categories,
    PaymentHints,
    BurdenDefaults,
    RenameHousehold,
    RenameHouseholdMember,
    LoanBalances,
    Transfer,
}

impl ManagementTool {
    pub(super) const ALL: [Self; 7] = [
        Self::Categories,
        Self::PaymentHints,
        Self::BurdenDefaults,
        Self::RenameHousehold,
        Self::RenameHouseholdMember,
        Self::LoanBalances,
        Self::Transfer,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Categories => "manage_categories",
            Self::PaymentHints => "manage_payment_hints",
            Self::BurdenDefaults => "manage_burden_defaults",
            Self::RenameHousehold => "rename_household",
            Self::RenameHouseholdMember => "rename_household_member",
            Self::LoanBalances => "list_loan_balances",
            Self::Transfer => "create_transfer",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let uuid = json!({"type":"string","format":"uuid"});
        let node = json!({"type":"string","minLength":1,"maxLength":100,"description":"ID returned by get_household_context, or its UUID."});
        let (description, properties, required, destructive, idempotent) = match self {
            Self::Categories => (
                "Create, rename, archive, restore, or move a category, or list or set chart colors, using the same household permissions as Horse Web. For move, read get_parent first and use the returned revision. Set parent_category_id to null or omit it to make a top-level category. Set chart_color to null to restore the automatic color. Archiving hides the category from new selections without deleting purchase history. Show the exact category and change to the user before applying it.",
                json!({
                    "household_id": uuid,
                    "action": {"type":"string","enum":["create","rename","archive","restore","list_colors","set_color","get_parent","move"]},
                    "name": {"type":"string","minLength":1,"maxLength":80,"description":"Required when creating or renaming."},
                    "category_id": node,
                    "parent_category_id": {"type":["string","null"],"description":"Active parent category ID, or null for a top-level category."},
                    "expected_revision": {"type":"integer","minimum":1,"description":"Required for move. Copy the revision from get_parent."},
                    "chart_color": {"type":["integer","null"],"minimum":0,"maximum":5,"description":"Required for set_color. Null restores the automatic chart color."},
                }),
                json!(["household_id", "action"]),
                true,
                false,
            ),
            Self::PaymentHints => (
                "Create or update an owner-managed payment hint, or delete a saved mapping. The optional card user is separate from the payer used for settlement. Show the exact mapping or deletion before calling. Do not make up or infer the payer for unmatched labels.",
                json!({
                    "household_id": uuid,
                    "action": {"type":"string","enum":["save","delete"]},
                    "hint_id": {"type":"string","format":"uuid","description":"Required for delete; omit for a new mapping."},
                    "label": {"type":"string","minLength":1,"maxLength":120,"description":"A payment hint, never a full card number."},
                    "payer": {"oneOf":[
                        {"type":"object","required":["kind","member_id"],"properties":{"kind":{"const":"member"},"member_id":node},"additionalProperties":false},
                        {"type":"object","required":["kind"],"properties":{"kind":{"enum":["shared","unknown"]}},"additionalProperties":false}
                    ]},
                    "used_by_member_id": node,
                }),
                json!(["household_id", "action"]),
                true,
                false,
            ),
            Self::BurdenDefaults => (
                "Read the effective expense weights on a Japan calendar date (get), or list future revisions and their version strings (list). Owners can schedule a new rule (create) or revise or cancel a future rule using its original_date and expected_version. Omit action for the existing set-at-date operation. These changes do not alter recorded purchases. Confirm the exact dates and weights before making changes.",
                json!({
                    "household_id": uuid,
                    "action": {"type":"string","enum":["list","get","create","revise","cancel"]},
                    "effective_from": {"type":"string","format":"date","description":"Requested date for get, or new effective date when writing."},
                    "original_date": {"type":"string","format":"date","description":"Existing scheduled date for revise or cancel."},
                    "expected_version": {"type":"string","pattern":"^[1-9][0-9]*$","description":"Copy the current version string from action list."},
                    "allocations": {
                        "type":"array","minItems":1,"maxItems":100,
                        "items":{"type":"object","required":["member_id","weight"],
                        "properties":{"member_id":node,"weight":{"type":"integer","minimum":1,"maximum":i32::MAX}},
                        "additionalProperties":false}
                    }
                }),
                json!(["household_id"]),
                true,
                false,
            ),
            Self::RenameHousehold => (
                "Rename a household as its owner. Read the current name and household_revision using get_household_context, then show the old and new names to the user before changing it. If the revision has changed, refresh and confirm again.",
                json!({
                    "household_id": uuid,
                    "name": {"type":"string","minLength":1,"maxLength":120},
                    "expected_revision": {"type":"string","pattern":"^[1-9][0-9]*$"},
                }),
                json!(["household_id", "name", "expected_revision"]),
                false,
                false,
            ),
            Self::RenameHouseholdMember => (
                "Change an active member's display name in one household. A member can change their own name and an owner can change any active member's name. Read members and household_revision using get_household_context and confirm the previous and new names before changing it. This does not change the member's ZITADEL login, membership or role.",
                json!({
                    "household_id": uuid,
                    "member_id": node,
                    "display_name": {"type":"string","minLength":1,"maxLength":120},
                    "expected_revision": {"type":"string","pattern":"^[1-9][0-9]*$"},
                }),
                json!([
                    "household_id",
                    "member_id",
                    "display_name",
                    "expected_revision"
                ]),
                false,
                false,
            ),
            Self::LoanBalances => (
                "List the household's recorded loans and current repayments. Use the unmodified next_cursor to get the next page and the returned loan_id and participants to record a repayment.",
                json!({
                    "household_id": uuid,
                    "limit": {"type":"integer","minimum":1,"maximum":100,"default":50},
                    "cursor": {"type":"string","minLength":1,"maxLength":2048},
                }),
                json!(["household_id"]),
                false,
                true,
            ),
            Self::Transfer => (
                "Record only a transfer that already happened: a shared deposit, settlement transfer, gift, loan, or repayment. Horse records it in the household ledger; it does not send money or schedule a payment. Show the household, participants, timestamp, and exact JPY amount to the user before recording. For a repayment, read current details with list_loan_balances and provide its loan_id. Reuse the same idempotency_key for the same real transfer.",
                json!({
                    "household_id": uuid,
                    "kind":{"type":"string","enum":["shared_deposit","settlement_transfer","gift","personal_transfer","loan","repayment"],"description":"Use settlement_transfer for personal payments toward household settlement. personal_transfer is a compatibility alias. Use gift only for transfers that should not affect settlement."},
                    "from_member_id":node,
                    "to_member_id":node,
                    "loan_id": {"type":"string","description":"Required only for a repayment. Use the ID from list_loan_balances or the recorded loan."},
                    "payment_account_id": {"type":"string","description":"Optional sending account for a personal transfer. Omit when no account is specified."},
                    "destination_account_id": {"type":"string","description":"Optional receiving account for a personal transfer. Omit when no account is specified."},
                    "amount_yen":{"type":"integer","minimum":1,"maximum":bookkeeping_domain::MAX_YEN},
                    "occurred_at":{"type":"string","format":"date-time","description":"Actual timestamp with an explicit timezone, not a planned date."},
                    "description":{"type":"string","maxLength":200,"description":"Optional note for a deposit or transfer."},
                    "idempotency_key":{"type":"string","minLength":1,"maxLength":200,"description":"Stable reference for this real transfer, reused across retries."}
                }),
                json!([
                    "household_id",
                    "kind",
                    "from_member_id",
                    "amount_yen",
                    "occurred_at",
                    "idempotency_key"
                ]),
                false,
                true,
            ),
        };
        let mut input_schema = object(json!({
            "type":"object",
            "properties":properties,
            "required":required,
            "additionalProperties":false
        }));
        if matches!(self, Self::BurdenDefaults) {
            input_schema.insert(
                "oneOf".to_owned(),
                json!([
                    {"not":{"required":["action"]}, "required":["effective_from","allocations"]},
                    {"properties":{"action":{"const":"list"}}, "required":["action"]},
                    {"properties":{"action":{"const":"get"}}, "required":["action","effective_from"]},
                    {"properties":{"action":{"const":"create"}}, "required":["action","effective_from","allocations"]},
                    {"properties":{"action":{"const":"revise"}}, "required":["action","original_date","expected_version","effective_from","allocations"]},
                    {"properties":{"action":{"const":"cancel"}}, "required":["action","original_date","expected_version"]}
                ]),
            );
        }
        Tool::new(self.name(), description, Arc::new(input_schema))
            .with_annotations(
                ToolAnnotations::new()
                    .read_only(matches!(self, Self::LoanBalances))
                    .destructive(destructive)
                    .idempotent(idempotent)
                    .open_world(false),
            )
            .with_meta(MetaObject(Map::from_iter([(
                "securitySchemes".to_owned(),
                json!([{"type":"oauth2","scopes":[]}]),
            )])))
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum CategoryArgs {
    Create {
        household_id: Uuid,
        name: String,
        parent_category_id: Option<String>,
    },
    Rename {
        household_id: Uuid,
        category_id: String,
        name: String,
    },
    GetParent {
        household_id: Uuid,
        category_id: String,
    },
    Move {
        household_id: Uuid,
        category_id: String,
        parent_category_id: Option<String>,
        expected_revision: i64,
    },
    Archive {
        household_id: Uuid,
        category_id: String,
    },
    Restore {
        household_id: Uuid,
        category_id: String,
    },
    ListColors {
        household_id: Uuid,
    },
    SetColor {
        household_id: Uuid,
        category_id: String,
        chart_color: Value,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum HintPayer {
    Member { member_id: String },
    Shared,
    Unknown,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum HintArgs {
    Save {
        household_id: Uuid,
        hint_id: Option<Uuid>,
        label: String,
        payer: HintPayer,
        used_by_member_id: Option<String>,
    },
    Delete {
        household_id: Uuid,
        hint_id: Uuid,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Allocation {
    member_id: String,
    weight: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BurdenDefaultsArgs {
    household_id: Uuid,
    effective_from: NaiveDate,
    allocations: Vec<Allocation>,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum TransferKind {
    SharedDeposit,
    #[serde(alias = "personal_transfer")]
    SettlementTransfer,
    Gift,
    Loan,
    Repayment,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameHouseholdArgs {
    household_id: Uuid,
    name: String,
    expected_revision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameHouseholdMemberArgs {
    household_id: Uuid,
    member_id: String,
    display_name: String,
    expected_revision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoanBalanceArgs {
    household_id: Uuid,
    limit: Option<i32>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferArgs {
    household_id: Uuid,
    kind: TransferKind,
    from_member_id: String,
    to_member_id: Option<String>,
    loan_id: Option<String>,
    payment_account_id: Option<String>,
    destination_account_id: Option<String>,
    amount_yen: i64,
    occurred_at: DateTime<Utc>,
    description: Option<String>,
    idempotency_key: String,
}

pub(super) async fn execute(
    schema: &Schema,
    pool: &PgPool,
    households: &[HouseholdContext],
    tool: ManagementTool,
    input: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input = Value::Object(input.unwrap_or_default());
    let payload = match tool {
        ManagementTool::Categories => {
            run_category(schema, pool, households, arguments(input)?).await?
        }
        ManagementTool::PaymentHints => run_hint(schema, households, arguments(input)?).await?,
        ManagementTool::BurdenDefaults => {
            run_burden_action(schema, pool, households, input).await?
        }
        ManagementTool::RenameHousehold => {
            run_rename_household(pool, households, arguments(input)?).await?
        }
        ManagementTool::RenameHouseholdMember => {
            run_rename_member(pool, households, arguments(input)?).await?
        }
        ManagementTool::LoanBalances => {
            run_loan_balances(schema, households, arguments(input)?).await?
        }
        ManagementTool::Transfer => run_transfer(schema, households, arguments(input)?).await?,
    };
    Ok(CallToolResult::structured(payload))
}

fn object(value: Value) -> Map<String, Value> {
    value
        .as_object()
        .cloned()
        .expect("MCP tool schema is an object")
}

async fn run_rename_household(
    pool: &PgPool,
    households: &[HouseholdContext],
    args: RenameHouseholdArgs,
) -> Result<Value, ErrorData> {
    let household = find_household(households, args.household_id)?;
    let revision = parse_household_revision(&args.expected_revision)?;
    let renamed = PostgresHouseholdMembership::new(pool.clone())
        .rename_household(RenameHouseholdCommand {
            actor_id: household.actor_id.to_string(),
            household_id: household.household_id.to_string(),
            name: args.name,
            expected_revision: Some(revision),
        })
        .await
        .map_err(|error| rename_error(error, "Only the current household owner can rename it."))?;
    Ok(json!({
        "household_id": renamed.household_id,
        "name": renamed.name,
        "household_revision": renamed.revision.to_string(),
    }))
}

async fn run_rename_member(
    pool: &PgPool,
    households: &[HouseholdContext],
    args: RenameHouseholdMemberArgs,
) -> Result<Value, ErrorData> {
    let household = find_household(households, args.household_id)?;
    let member_id = checked_id(&args.member_id, NodeKind::Member)?;
    let renamed = PostgresHouseholdMembership::new(pool.clone())
        .rename_member(RenameHouseholdMemberCommand {
            actor_id: household.actor_id.to_string(),
            household_id: household.household_id.to_string(),
            member_id: member_id.to_string(),
            display_name: args.display_name,
            expected_revision: Some(parse_household_revision(&args.expected_revision)?),
        })
        .await
        .map_err(|error| {
            rename_error(
                error,
                "Only the household owner or the active member can change this display name.",
            )
        })?;
    Ok(json!({
        "household_id": renamed.household_id,
        "member_id": encode(NodeKind::Member, member_id).as_str(),
        "display_name": renamed.display_name,
        "household_revision": renamed.revision.to_string(),
    }))
}

fn parse_household_revision(input: &str) -> Result<i64, ErrorData> {
    input
        .parse::<i64>()
        .ok()
        .filter(|revision| *revision > 0 && revision.to_string() == input)
        .ok_or_else(|| invalid("Copy household_revision from get_household_context."))
}

fn rename_error(error: MembershipHandlerError, forbidden_message: &'static str) -> ErrorData {
    match error {
        MembershipHandlerError::Decision(MembershipError::InvalidName) => {
            invalid("Enter a name of 1 to 120 characters.")
        }
        MembershipHandlerError::Decision(MembershipError::Forbidden)
        | MembershipHandlerError::NotFound => invalid(forbidden_message),
        MembershipHandlerError::Conflict => ErrorData::invalid_params(
            "The household changed. Refresh get_household_context and confirm the change again.",
            Some(json!({"code": "HOUSEHOLD_REVISION_CHANGED"})),
        ),
        error => {
            tracing::error!(?error, "Household name update failed");
            ErrorData::internal_error("Could not update the name.", None)
        }
    }
}

fn arguments<T: DeserializeOwned>(input: Value) -> Result<T, ErrorData> {
    serde_json::from_value(input)
        .map_err(|_| invalid("Check the required fields and data types for this action."))
}

fn invalid(message: &'static str) -> ErrorData {
    ErrorData::invalid_params(message, None)
}

fn checked_text(input: &str, max: usize) -> Result<&str, ErrorData> {
    let text = input.trim();
    if text.is_empty() || text.chars().count() > max || text.chars().any(char::is_control) {
        return Err(invalid(
            "Enter a non-empty value within the supported length.",
        ));
    }
    Ok(text)
}

pub(super) fn find_household(
    households: &[HouseholdContext],
    id: Uuid,
) -> Result<&HouseholdContext, ErrorData> {
    households
        .iter()
        .find(|household| household.household_id == id)
        .ok_or_else(|| invalid("Household not available. Call get_household_context first."))
}

pub(super) fn checked_id(input: &str, kind: NodeKind) -> Result<Uuid, ErrorData> {
    if input.len() > 100 {
        return Err(invalid("Use an identifier from get_household_context."));
    }
    Uuid::parse_str(input)
        .or_else(|_| decode(input, kind))
        .map_err(|_| invalid("Use an identifier of the correct type from get_household_context."))
}

async fn checked_category(
    pool: &PgPool,
    household_id: Uuid,
    value: &str,
) -> Result<String, ErrorData> {
    let id = checked_id(value, NodeKind::Category)?;
    let mut connection = pool.get().await.map_err(|_| mutation_failure())?;
    let in_household = diesel::select(exists(
        categories::table
            .filter(categories::household_id.eq(household_id))
            .filter(categories::id.eq(id)),
    ))
    .get_result::<bool>(&mut connection)
    .await
    .map_err(|_| mutation_failure())?;
    if !in_household {
        return Err(invalid("The category does not belong to this household."));
    }
    Ok(encode(NodeKind::Category, id).to_string())
}

fn mutation_failure() -> ErrorData {
    ErrorData::internal_error(
        "Horse could not complete this operation. Do not assume it succeeded.",
        None,
    )
}

pub(super) async fn run_graphql(
    schema: &Schema,
    household: &HouseholdContext,
    document: &'static str,
    variables: Value,
    output: &'static str,
) -> Result<Value, ErrorData> {
    let response = schema
        .execute(
            Request::new(document)
                .variables(Variables::from_json(variables))
                .data(Actor(household.actor_id)),
        )
        .await;
    if !response.errors.is_empty() {
        tracing::warn!(
            errors = response.errors.len(),
            "MCP management operation rejected"
        );
        return Err(mutation_failure());
    }
    let data = response.data.into_json().map_err(|_| mutation_failure())?;
    data.get(output)
        .cloned()
        .filter(|value| !value.is_null())
        .ok_or_else(mutation_failure)
}

pub(super) fn union_result(result: Value) -> Result<Value, ErrorData> {
    match result["__typename"].as_str() {
        Some(kind) if kind.ends_with("Success") => Ok(result),
        _ => {
            let detail = result
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("REJECTED");
            Err(ErrorData::invalid_params(
                "Horse rejected this operation. Check identifiers, permissions, and re-used operation keys.",
                Some(json!({"code":detail})),
            ))
        }
    }
}

const CREATE_CATEGORY: &str = "mutation($input: CreateCategoryInput!) {
  result:createCategory(input:$input) {
    __typename ... on CreateCategorySuccess { result { id name archived parentId } }
    ... on MutationError { code message }
  }
}";
const RENAME_CATEGORY: &str = "mutation($input: UpdateCategoryNameInput!) {
  result:updateCategoryName(input:$input) {
    __typename ... on UpdateCategoryNameSuccess { result { id name archived parentId } }
    ... on MutationError { code message }
  }
}";
const ARCHIVE_CATEGORY: &str = "mutation($input: SetCategoryArchivedInput!) {
  result:setCategoryArchived(input:$input) {
    __typename ... on SetCategoryArchivedSuccess { result { id name archived parentId } }
    ... on MutationError { code message }
  }
}";
const SAVE_HINT: &str = "mutation($input: SavePaymentIdentifierInput!) {
  result:savePaymentIdentifier(input:$input) { id label payer memberId usedByMemberId }
}";
const DELETE_HINT: &str = "mutation($household:ID!,$hint:ID!) {
  result:deletePaymentIdentifier(householdId:$household,id:$hint)
}";
const SET_BURDEN_DEFAULTS: &str = "mutation($input: SetMemberAllocationDefaultsInput!) {
  result:setMemberAllocationDefaults(input:$input) {
    __typename ... on SetMemberAllocationDefaultsSuccess { effectiveFrom }
    ... on MutationError { code }
  }
}";
const RECORD_DEPOSIT: &str = "mutation($input: RecordSharedDepositInput!) {
  result:recordSharedDeposit(input:$input) {
    __typename ... on RecordSharedDepositSuccess { depositId }
    ... on MutationError { code }
  }
}";
const RECORD_TRANSFER: &str = "mutation($input: RecordTransferInput!) {
  result:recordTransfer(input:$input) {
    __typename ... on RecordTransferSuccess { result {
      id
      ... on LoanTransferLedgerEntry {
        loan { id lenderMemberId borrowerMemberId principalYen repaidYen balanceYen createdAt }
      }
    } }
    ... on MutationError { code }
  }
}";
const RECORD_REPAYMENT: &str = "mutation($input: RecordRepaymentInput!) {
  result:recordRepayment(input:$input) {
    __typename ... on RecordRepaymentSuccess { result {
      id
      ... on RepaymentTransferLedgerEntry {
        loan { id lenderMemberId borrowerMemberId principalYen repaidYen balanceYen createdAt }
      }
    } }
    ... on MutationError { code }
  }
}";
const LOAN_BALANCES: &str = "query($household:ID!,$limit:Int!,$cursor:String) {
  result:loanBalances(householdId:$household,first:$limit,after:$cursor) {
    edges { node { id lenderMemberId borrowerMemberId principalYen repaidYen balanceYen createdAt } }
    totalCount
    pageInfo { hasNextPage endCursor }
  }
}";

async fn run_category(
    schema: &Schema,
    pool: &PgPool,
    households: &[HouseholdContext],
    args: CategoryArgs,
) -> Result<Value, ErrorData> {
    let archive = matches!(&args, CategoryArgs::Archive { .. });
    let (entry, document, data) = match args {
        CategoryArgs::ListColors { household_id } => {
            let entry = find_household(households, household_id)?;
            return category_colors::list_payload(pool, household_id, entry.actor_id)
                .await
                .map_err(category_color_error);
        }
        CategoryArgs::SetColor {
            household_id,
            category_id,
            chart_color,
        } => {
            let entry = find_household(households, household_id)?;
            let id = checked_id(&category_id, NodeKind::Category)?;
            let color = category_colors::parse_color(&chart_color).ok_or_else(|| {
                invalid("Use a chart_color from 0 to 5, or null for automatic color.")
            })?;
            let row = category_color::set(pool, household_id, entry.actor_id, id, color)
                .await
                .map_err(category_color_error)?;
            return Ok(category_colors::to_json(row));
        }
        CategoryArgs::Create {
            household_id,
            name,
            parent_category_id,
        } => {
            let entry = find_household(households, household_id)?;
            let parent_id = match parent_category_id {
                Some(parent) => Some(checked_category(pool, household_id, &parent).await?),
                None => None,
            };
            (
                entry,
                CREATE_CATEGORY,
                json!({
                    "householdId":encode_household_id(household_id).to_string(),
                    "name":checked_text(&name,80)?,
                    "parentId":parent_id,
                }),
            )
        }
        CategoryArgs::GetParent {
            household_id,
            category_id,
        } => {
            let entry = find_household(households, household_id)?;
            let category_id = checked_category(pool, household_id, &category_id).await?;
            let snapshot = run_graphql(
                schema,
                entry,
                "query($household:ID!,$category:ID!) {
                    result:categoryParentEdit(householdId:$household,categoryId:$category) {
                        categoryId parentId revision
                    }
                }",
                json!({"household":encode_household_id(household_id).to_string(),"category":category_id}),
                "result",
            ).await?;
            return Ok(category_parent_payload(&snapshot));
        }
        CategoryArgs::Move {
            household_id,
            category_id,
            parent_category_id,
            expected_revision,
        } => {
            let entry = find_household(households, household_id)?;
            let category_id = encode(
                NodeKind::Category,
                checked_id(&category_id, NodeKind::Category)?,
            );
            let parent = parent_category_id
                .as_deref()
                .map(|id| {
                    checked_id(id, NodeKind::Category)
                        .map(|id| encode(NodeKind::Category, id).to_string())
                })
                .transpose()?;
            let outcome = category_mutation_result(run_graphql(
                schema,
                entry,
                "mutation($input:UpdateCategoryParentInput!) {
                    result:updateCategoryParent(input:$input) {
                        __typename
                        ... on UpdateCategoryParentSuccess { result { categoryId parentId revision } }
                        ... on MutationError { code message }
                    }
                }",
                json!({"input":{
                    "householdId":encode_household_id(household_id).to_string(),
                    "categoryId":category_id.as_str(),
                    "parentId":parent,
                    "expectedRevision":expected_revision,
                }}),
                "result",
            ).await?)?;
            return Ok(category_parent_payload(&outcome["result"]));
        }
        CategoryArgs::Rename {
            household_id,
            category_id,
            name,
        } => {
            let entry = find_household(households, household_id)?;
            let id = checked_category(pool, household_id, &category_id).await?;
            (
                entry,
                RENAME_CATEGORY,
                json!({"categoryId":id,"name":checked_text(&name,80)?}),
            )
        }
        CategoryArgs::Archive {
            household_id,
            category_id,
        }
        | CategoryArgs::Restore {
            household_id,
            category_id,
        } => {
            let entry = find_household(households, household_id)?;
            let id = checked_category(pool, household_id, &category_id).await?;
            (
                entry,
                ARCHIVE_CATEGORY,
                json!({"categoryId":id,"archived":archive}),
            )
        }
    };
    let outcome = category_mutation_result(
        run_graphql(schema, entry, document, json!({"input":data}), "result").await?,
    )?;
    Ok(json!({"category":outcome["result"]}))
}

fn category_mutation_result(result: Value) -> Result<Value, ErrorData> {
    let message = result["message"].as_str().map(str::to_owned);
    union_result(result).map_err(|fallback| match message {
        Some(message) => ErrorData::invalid_params(message, fallback.data),
        None => fallback,
    })
}

fn category_parent_payload(snapshot: &Value) -> Value {
    json!({
        "category_id":snapshot["categoryId"],
        "parent_category_id":snapshot["parentId"],
        "revision":snapshot["revision"],
    })
}

fn category_color_error(error: CategoryWorkflowError) -> ErrorData {
    match error {
        CategoryWorkflowError::NotAMember | CategoryWorkflowError::CategoryNotFound => {
            invalid("The category or household is not available to this user.")
        }
        error => {
            tracing::warn!(?error, "MCP category color operation failed");
            mutation_failure()
        }
    }
}

fn member_id(input: &str) -> Result<String, ErrorData> {
    Ok(encode(NodeKind::Member, checked_id(input, NodeKind::Member)?).to_string())
}

async fn run_hint(
    schema: &Schema,
    households: &[HouseholdContext],
    args: HintArgs,
) -> Result<Value, ErrorData> {
    match args {
        HintArgs::Save {
            household_id,
            hint_id,
            label,
            payer,
            used_by_member_id,
        } => {
            let household = find_household(households, household_id)?;
            let label = checked_text(&label, 120)?;
            let (payer, payer_member) = match payer {
                HintPayer::Member { member_id: value } => ("MEMBER", Some(member_id(&value)?)),
                HintPayer::Shared => ("SHARED", None),
                HintPayer::Unknown => ("UNKNOWN", None),
            };
            let data = run_graphql(
                schema,
                household,
                SAVE_HINT,
                json!({"input":{
                    "householdId":encode_household_id(household_id).to_string(),
                    "id":hint_id,
                    "label":label,
                    "payer":payer,
                    "memberId":payer_member,
                    "usedByMemberId":used_by_member_id.as_deref().map(member_id).transpose()?,
                }}),
                "result",
            )
            .await?;
            Ok(json!({"hint":data}))
        }
        HintArgs::Delete {
            household_id,
            hint_id,
        } => {
            let household = find_household(households, household_id)?;
            let deleted = run_graphql(
                schema,
                household,
                DELETE_HINT,
                json!({
                    "household":encode_household_id(household_id).to_string(),"hint":hint_id,
                }),
                "result",
            )
            .await?;
            if deleted != Value::Bool(true) {
                return Err(invalid("The payment hint was not found in this household."));
            }
            Ok(json!({"deleted":true,"hint_id":hint_id}))
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectiveBurdenArgs {
    effective_from: NaiveDate,
}

async fn run_burden_action(
    schema: &Schema,
    pool: &PgPool,
    households: &[HouseholdContext],
    mut input: Value,
) -> Result<Value, ErrorData> {
    let Some(fields) = input.as_object_mut() else {
        return Err(invalid(
            "Check the required fields and data types for this action.",
        ));
    };
    if !fields.contains_key("action") {
        return run_burden_defaults(schema, households, arguments(input)?).await;
    }
    let household_id = arguments(fields.remove("household_id").unwrap_or(Value::Null))?;
    let entry = find_household(households, household_id)?;
    match fields.get("action").and_then(Value::as_str) {
        Some("list") if fields.len() == 1 => {
            let rows = scheduled_revisions(pool, entry.actor_id, household_id)
                .await
                .map_err(burden_error)?;
            Ok(json!({"scheduled": member_allocation_schedule::revisions_json(rows)}))
        }
        Some("get") => {
            fields.remove("action");
            let selection: EffectiveBurdenArgs = arguments(input)?;
            let weights = get_member_allocation_defaults(
                pool,
                entry.actor_id,
                household_id,
                selection.effective_from,
            )
            .await
            .map_err(burden_error)?;
            let allocations = weights
                .into_iter()
                .map(|weight| {
                    json!({
                        "member_id": encode(NodeKind::Member, weight.member_id).as_str(),
                        "weight": weight.weight,
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({"effective_from": selection.effective_from, "allocations": allocations}))
        }
        _ => {
            member_allocation_schedule::apply_change(
                pool,
                entry.actor_id,
                household_id,
                arguments(input)?,
            )
            .await
            .map_err(burden_error)?;
            Ok(json!({"updated": true}))
        }
    }
}

fn burden_error(error: MemberAllocationError) -> ErrorData {
    let (code, message) = match error {
        MemberAllocationError::Invalid(_) => (
            "INVALID_ALLOCATION",
            "Use a valid date and one positive weight per selected member of this household.",
        ),
        MemberAllocationError::NotFound => (
            "HOUSEHOLD_UNAVAILABLE",
            "This household is unavailable, or the requested change requires its owner.",
        ),
        MemberAllocationError::Conflict => (
            "STALE_SCHEDULE",
            "The schedule changed or the replacement date is taken. List the schedule again.",
        ),
        MemberAllocationError::Started => (
            "ALLOCATION_ALREADY_STARTED",
            "Only a future rule can be changed or canceled. Create a new rule instead.",
        ),
        MemberAllocationError::Unchanged => (
            "UNCHANGED_ALLOCATION",
            "The proposed weights do not change the household's burden ratios.",
        ),
        error => {
            tracing::warn!(?error, "MCP allocation schedule operation failed");
            return mutation_failure();
        }
    };
    ErrorData::invalid_params(message, Some(json!({"code": code})))
}

async fn run_burden_defaults(
    schema: &Schema,
    households: &[HouseholdContext],
    args: BurdenDefaultsArgs,
) -> Result<Value, ErrorData> {
    let household = find_household(households, args.household_id)?;
    let allocations = checked_allocations(args.allocations)?;
    let data = union_result(
        run_graphql(
            schema,
            household,
            SET_BURDEN_DEFAULTS,
            json!({"input":{
                "householdId":encode_household_id(args.household_id).to_string(),
                "effectiveFrom":args.effective_from.to_string(),
                "allocations":allocations,
            }}),
            "result",
        )
        .await?,
    )?;
    Ok(json!({"effective_from":data["effectiveFrom"]}))
}

fn checked_allocations(allocations: Vec<Allocation>) -> Result<Vec<Value>, ErrorData> {
    if allocations.is_empty() || allocations.len() > 100 {
        return Err(invalid(
            "Provide a non-empty list of positive member weights.",
        ));
    }
    let mut seen = HashSet::new();
    allocations.into_iter().map(|allocation| {
        let id = checked_id(&allocation.member_id, NodeKind::Member)?;
        if allocation.weight <= 0 || !seen.insert(id) {
            return Err(invalid("Each member must occur once with a positive weight."));
        }
        Ok(json!({"memberId":encode(NodeKind::Member,id).to_string(),"weight":allocation.weight}))
    }).collect()
}

async fn run_loan_balances(
    schema: &Schema,
    households: &[HouseholdContext],
    args: LoanBalanceArgs,
) -> Result<Value, ErrorData> {
    let household = find_household(households, args.household_id)?;
    let limit = args.limit.unwrap_or(50);
    if !(1..=100).contains(&limit)
        || args
            .cursor
            .as_ref()
            .is_some_and(|cursor| cursor.is_empty() || cursor.len() > 2048)
    {
        return Err(invalid(
            "Use a limit of 1 to 100 and the cursor returned with the previous page.",
        ));
    }
    let result = run_graphql(
        schema,
        household,
        LOAN_BALANCES,
        json!({
            "household": encode_household_id(args.household_id).as_str(),
            "limit": limit,
            "cursor": args.cursor,
        }),
        "result",
    )
    .await?;
    let loans: Vec<_> = result["edges"]
        .as_array()
        .ok_or_else(mutation_failure)?
        .iter()
        .map(|edge| loan_payload(&edge["node"]))
        .collect();
    let more = result["pageInfo"]["hasNextPage"]
        .as_bool()
        .unwrap_or_default();
    Ok(json!({
        "loans": loans,
        "total_count": result["totalCount"],
        "next_cursor": if more { result["pageInfo"]["endCursor"].clone() } else { Value::Null },
    }))
}

fn loan_payload(loan: &Value) -> Value {
    json!({
        "loan_id": loan["id"],
        "lender_member_id": loan["lenderMemberId"],
        "borrower_member_id": loan["borrowerMemberId"],
        "principal_yen": loan["principalYen"],
        "repaid_yen": loan["repaidYen"],
        "balance_yen": loan["balanceYen"],
        "created_at": loan["createdAt"],
    })
}

async fn run_transfer(
    schema: &Schema,
    households: &[HouseholdContext],
    args: TransferArgs,
) -> Result<Value, ErrorData> {
    let household = find_household(households, args.household_id)?;
    let (document, input) = transfer_input(&args, Utc::now())?;
    let result = union_result(
        run_graphql(
            schema,
            household,
            document,
            json!({"input":input}),
            "result",
        )
        .await?,
    )?;
    let id = result.get("depositId").unwrap_or(&result["result"]["id"]);
    let mut response = json!({"record_id":id,"kind":args.kind,"recorded":true,"money_moved":false});
    if let Some(loan) = result["result"].get("loan") {
        response["loan"] = loan_payload(loan);
    }
    Ok(response)
}

fn transfer_input(
    args: &TransferArgs,
    now: DateTime<Utc>,
) -> Result<(&'static str, Value), ErrorData> {
    if !(1..=bookkeeping_domain::MAX_YEN).contains(&args.amount_yen) || args.occurred_at > now {
        return Err(invalid(
            "Use a positive yen amount and the actual, non-future transfer timestamp.",
        ));
    }
    let key = checked_text(&args.idempotency_key, 200)?;
    if key.len() > 200 {
        return Err(invalid("The operation key must be at most 200 bytes."));
    }
    let household_id = encode_household_id(args.household_id).to_string();
    let from = member_id(&args.from_member_id)?;
    let at = args.occurred_at.to_rfc3339();
    let amount = args.amount_yen;
    let description = args.description.as_deref().map(str::trim);
    if description
        .is_some_and(|text| text.chars().count() > 200 || text.chars().any(char::is_control))
    {
        return Err(invalid(
            "The description must be at most 200 characters without control characters.",
        ));
    }
    if !matches!(args.kind, TransferKind::Repayment) && args.loan_id.is_some() {
        return Err(invalid("Only a repayment takes a loan_id."));
    }
    match args.kind {
        TransferKind::SharedDeposit => {
            if args.to_member_id.is_some()
                || args.payment_account_id.is_some()
                || args.destination_account_id.is_some()
            {
                return Err(invalid(
                    "A shared deposit has no receiving member or personal account.",
                ));
            }
            Ok((
                RECORD_DEPOSIT,
                json!({
                    "householdId":household_id,"memberId":from,"amountYen":amount,"occurredAt":at,"idempotencyKey":key,
                    "description":description.filter(|value| !value.is_empty()),
                }),
            ))
        }
        kind => {
            let to = member_id(
                args.to_member_id
                    .as_deref()
                    .ok_or_else(|| invalid("Provide the receiving member."))?,
            )?;
            if from == to {
                return Err(invalid(
                    "The sending and receiving members must be different.",
                ));
            }
            let account = |value: Option<&str>| {
                value
                    .map(|id| {
                        checked_id(id, NodeKind::Account)
                            .map(|id| encode(NodeKind::Account, id).to_string())
                    })
                    .transpose()
            };
            let mut input = json!({
                "householdId": household_id,
                "fromMemberId": from,
                "toMemberId": to,
                "amountYen": amount,
                "occurredAt": at,
                "idempotencyKey": key,
            });
            if let Some(account_id) = account(args.payment_account_id.as_deref())? {
                input["paymentAccountId"] = json!(account_id);
            }
            if let Some(account_id) = account(args.destination_account_id.as_deref())? {
                input["destinationAccountId"] = json!(account_id);
            }
            let (operation, default_description) = match kind {
                TransferKind::Repayment => {
                    let loan_id = args
                        .loan_id
                        .as_deref()
                        .ok_or_else(|| invalid("Provide the loan_id from list_loan_balances."))?;
                    let loan_id = checked_id(loan_id, NodeKind::LoanBalance)?;
                    input["loanId"] = json!(encode(NodeKind::LoanBalance, loan_id).as_str());
                    (RECORD_REPAYMENT, "貸付の返済")
                }
                TransferKind::Gift => {
                    input["kind"] = json!("GIFT");
                    (RECORD_TRANSFER, "贈与")
                }
                TransferKind::SettlementTransfer => {
                    input["kind"] = json!("ADVANCE");
                    (RECORD_TRANSFER, "精算")
                }
                TransferKind::Loan => {
                    input["kind"] = json!("LOAN");
                    (RECORD_TRANSFER, "貸付")
                }
                TransferKind::SharedDeposit => unreachable!(),
            };
            input["description"] = json!(
                description
                    .filter(|value| !value.is_empty())
                    .unwrap_or(default_description)
            );
            Ok((operation, input))
        }
    }
}

#[cfg(test)]
#[path = "mcp_loan_db_test.rs"]
mod loan_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer(kind: TransferKind, destination: Option<&str>) -> TransferArgs {
        let occurred_at = "2026-12-18T03:00:00Z".parse().unwrap();
        TransferArgs {
            household_id: Uuid::from_u128(1),
            kind,
            from_member_id: Uuid::from_u128(2).to_string(),
            to_member_id: destination.map(str::to_owned),
            loan_id: None,
            payment_account_id: None,
            destination_account_id: None,
            amount_yen: 2500,
            occurred_at,
            description: None,
            idempotency_key: "statement-entry-20261218".to_owned(),
        }
    }

    #[test]
    fn transfer_kinds_have_distinct_ledger_effects_with_one_retry_key() {
        let other_member = Uuid::from_u128(3).to_string();
        let deposit = TransferArgs {
            description: Some("  共用口座への入金  ".to_owned()),
            ..transfer(TransferKind::SharedDeposit, None)
        };
        let gift = transfer(TransferKind::Gift, Some(&other_member));
        let settlement = transfer(TransferKind::SettlementTransfer, Some(&other_member));
        let now = "2026-12-19T00:00:00Z".parse().unwrap();
        let (operation, input) = transfer_input(&deposit, now).unwrap();
        assert_eq!(operation, RECORD_DEPOSIT);
        assert_eq!(input["idempotencyKey"], deposit.idempotency_key);
        assert_eq!(input["description"], "共用口座への入金");
        assert_eq!(transfer_input(&deposit, now).unwrap().1, input);
        assert!(input.get("poolId").is_none());
        assert_eq!(transfer_input(&gift, now).unwrap().1["kind"], "GIFT");
        assert_eq!(
            transfer_input(&settlement, now).unwrap().1["kind"],
            "ADVANCE"
        );
    }

    #[test]
    fn personal_transfer_and_settlement_transfer_have_one_canonical_payload() {
        let from = Uuid::from_u128(2);
        let to = Uuid::from_u128(3);
        let fixture = |kind| {
            serde_json::from_value::<TransferArgs>(json!({
                "household_id": Uuid::from_u128(1),
                "kind": kind,
                "from_member_id": from,
                "to_member_id": to,
                "amount_yen": 100,
                "occurred_at": "2026-12-18T03:00:00Z",
                "idempotency_key": "the-same-transfer",
            }))
            .unwrap()
        };
        let legacy = fixture("personal_transfer");
        let canonical = fixture("settlement_transfer");
        let now = "2026-12-19T00:00:00Z".parse().unwrap();
        assert_eq!(json!(legacy.kind), "settlement_transfer");
        let legacy_input = transfer_input(&legacy, now).unwrap();
        let canonical_input = transfer_input(&canonical, now).unwrap();
        assert_eq!(legacy_input, canonical_input);
        assert_eq!(canonical_input.1["kind"], "ADVANCE");
    }

    #[test]
    fn ambiguous_participants_future_dates_and_duplicate_allocations_are_rejected() {
        let member = Uuid::from_u128(2).to_string();
        let now = "2026-12-19T00:00:00Z".parse().unwrap();
        assert!(
            transfer_input(&transfer(TransferKind::SharedDeposit, Some(&member)), now).is_err()
        );
        assert!(
            transfer_input(
                &transfer(TransferKind::SettlementTransfer, Some(&member)),
                now
            )
            .is_err()
        );
        assert!(transfer_input(&transfer(TransferKind::Gift, None), now).is_err());
        let deposit = transfer(TransferKind::SharedDeposit, None);
        assert!(transfer_input(&deposit, "2026-12-17T00:00:00Z".parse().unwrap()).is_err());
        assert!(
            transfer_input(
                &TransferArgs {
                    amount_yen: 0,
                    ..deposit
                },
                now
            )
            .is_err()
        );

        let opaque_member = encode(NodeKind::Member, Uuid::from_u128(2)).to_string();
        assert!(
            checked_allocations(vec![
                Allocation {
                    member_id: member,
                    weight: 2
                },
                Allocation {
                    member_id: opaque_member,
                    weight: 3
                },
            ])
            .is_err()
        );
    }

    #[test]
    fn downstream_mutations_do_not_allow_an_unavailable_household() {
        let households = [HouseholdContext {
            household_id: Uuid::from_u128(1),
            name: "Test".to_owned(),
            actor_id: Uuid::from_u128(2),
        }];
        assert!(find_household(&households, Uuid::from_u128(1)).is_ok());
        assert!(find_household(&households, Uuid::from_u128(2)).is_err());
        assert!(
            checked_id(
                encode(NodeKind::Category, Uuid::from_u128(2)).as_str(),
                NodeKind::Member,
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn settings_tools_share_web_category_and_schedule_rules() {
        use diesel_async::SimpleAsyncConnection;
        use horse_graphql_api::{MutationRoot, QueryRoot, subscriptions::SubscriptionRoot};
        use household_application::household_query::HouseholdQuery;
        use household_postgres::household_query::PostgresHouseholdQuery;

        let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
        horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
        let pool = horse_postgres_common::connect(postgres.connection_url())
            .await
            .unwrap();
        {
            let mut conn = pool.get().await.unwrap();
            conn.batch_execute(
                r#"
                INSERT INTO households (id, name)
                  VALUES ('00000000-0000-0000-0000-000000000001', 'Home');
                INSERT INTO members (id, oidc_subject, display_name) VALUES
                  ('00000000-0000-0000-0000-000000000002', 'owner', 'Owner'),
                  ('00000000-0000-0000-0000-000000000003', 'member', 'Member');
                INSERT INTO household_members (household_id, member_id, role) VALUES
                  ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002', 'OWNER'),
                  ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'MEMBER');
                INSERT INTO categories (id, household_id, name)
                  VALUES ('00000000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000001', 'Food');
                "#,
            )
            .await
            .unwrap();
        }

        let schema = Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
            .data(Arc::new(PostgresHouseholdQuery::new(pool.clone())) as Arc<dyn HouseholdQuery>)
            .finish();
        let (household, owner, member, category) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let call = async |actor, tool, args: Value| {
            let households = [HouseholdContext {
                household_id: household,
                actor_id: actor,
                name: "Home".to_owned(),
            }];
            execute(&schema, &pool, &households, tool, args.as_object().cloned())
                .await
                .map(|result| result.structured_content.unwrap())
        };
        let colors = ManagementTool::Categories;
        let color_request = |color| {
            json!({
                "household_id": household, "action": "set_color",
                "category_id": category, "chart_color": color,
            })
        };
        assert_eq!(
            call(member, colors, color_request(json!(5))).await.unwrap()["chart_color"],
            5
        );
        let listed = call(
            member,
            colors,
            json!({"household_id": household, "action": "list_colors"}),
        )
        .await
        .unwrap();
        assert_eq!(listed["colors"][0]["chart_color"], 5);
        assert_eq!(
            call(member, colors, color_request(Value::Null))
                .await
                .unwrap()["chart_color"],
            Value::Null
        );

        let schedule = ManagementTool::BurdenDefaults;
        let future = Utc::now().date_naive() + chrono::Days::new(4);
        let future_target = future + chrono::Days::new(1);
        let desired =
            json!([{"member_id": owner, "weight": 1}, {"member_id": member, "weight": 3}]);
        let create = json!({
            "household_id": household, "action":"create",
            "effective_from": future, "allocations": desired,
        });
        let denied = call(member, schedule, create.clone()).await.unwrap_err();
        assert_eq!(denied.data.unwrap()["code"], "HOUSEHOLD_UNAVAILABLE");
        call(owner, schedule, create).await.unwrap();
        let list = json!({"household_id": household, "action": "list"});
        let current = call(member, schedule, list.clone()).await.unwrap();
        let version = current["scheduled"][0]["version"].as_str().unwrap();
        let revise = json!({
            "household_id": household, "action": "revise",
            "original_date": future, "expected_version": version,
            "effective_from": future_target, "allocations": desired,
        });
        call(owner, schedule, revise).await.unwrap();
        let old_cancel = json!({
            "household_id": household, "action": "cancel",
            "original_date": future, "expected_version": version,
        });
        let stale = call(owner, schedule, old_cancel).await.unwrap_err();
        assert_eq!(stale.data.unwrap()["code"], "STALE_SCHEDULE");
        let current = call(member, schedule, list.clone()).await.unwrap();
        let version = current["scheduled"][0]["version"].as_str().unwrap();
        assert_eq!(
            current["scheduled"][0]["effective_from"],
            json!(future_target)
        );
        let weights = call(
            member,
            schedule,
            json!({"household_id": household, "action": "get", "effective_from": future_target}),
        )
        .await
        .unwrap();
        assert_eq!(weights["allocations"][1]["weight"], 3);
        call(
            owner,
            schedule,
            json!({
                "household_id": household, "action": "cancel",
                "original_date": future_target, "expected_version": version,
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            call(member, schedule, list).await.unwrap()["scheduled"],
            json!([])
        );

        use horse_postgres_common::schema::public::households;
        let revision = {
            let mut conn = pool.get().await.unwrap();
            households::table
                .find(household)
                .select(households::revision)
                .first::<i64>(&mut *conn)
                .await
                .unwrap()
                .to_string()
        };
        let rename = |name| {
            json!({
                "household_id": household, "expected_revision": revision, "name": name,
            })
        };
        let tool = ManagementTool::RenameHousehold;
        assert!(call(member, tool, rename("Blocked")).await.is_err());
        let renamed = call(owner, tool, rename("  Family household  "))
            .await
            .unwrap();
        assert_eq!(renamed["name"], "Family household");
        assert_ne!(
            renamed["household_revision"].as_str(),
            Some(revision.as_str())
        );
        let stale = call(owner, tool, rename("Stale")).await.unwrap_err();
        assert_eq!(stale.data.unwrap()["code"], "HOUSEHOLD_REVISION_CHANGED");

        let context = [HouseholdContext {
            household_id: household,
            actor_id: member,
            name: "Old cached name".into(),
        }];
        let listed_members = async || {
            super::super::read_tools::execute(
                &schema,
                &pool,
                &context,
                super::super::read_tools::ReadParameters::Context,
                json!({"household_id": household}).as_object().cloned(),
            )
            .await
            .unwrap()
            .structured_content
            .unwrap()
        };
        let before = listed_members().await;
        let revision = before["household_revision"].as_str().unwrap();
        assert_eq!(before["household"]["name"], "Family household");
        assert_eq!(before["household_revision"], renamed["household_revision"]);
        let member_node_id = encode(NodeKind::Member, member);
        let member_name = |target| {
            json!({
                "household_id": household, "member_id": target,
                "display_name": "  Household nickname  ", "expected_revision": revision,
            })
        };
        let tool = ManagementTool::RenameHouseholdMember;
        assert!(
            call(
                member,
                tool,
                member_name(encode(NodeKind::Member, owner).to_string()),
            )
            .await
            .is_err()
        );
        let nickname = call(member, tool, member_name(member_node_id.to_string()))
            .await
            .unwrap();
        assert_eq!(nickname["member_id"], member_node_id.as_str());
        assert_eq!(nickname["display_name"], "Household nickname");
        let after = listed_members().await;
        assert_eq!(after["household_revision"], nickname["household_revision"]);
        let new_name = after["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["member_id"] == member_node_id.as_str())
            .unwrap();
        assert_eq!(new_name["display_name"], "Household nickname");
        assert_eq!(new_name["role"], "MEMBER");
        assert_eq!(new_name["login_linked"], true);
        let stale = call(owner, tool, member_name(member_node_id.to_string()))
            .await
            .unwrap_err();
        assert_eq!(stale.data.unwrap()["code"], "HOUSEHOLD_REVISION_CHANGED");
    }
}
