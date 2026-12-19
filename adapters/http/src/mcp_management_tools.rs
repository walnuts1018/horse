use async_graphql::{Request, Variables};
use chrono::{DateTime, NaiveDate, Utc};
use diesel::{ExpressionMethods, QueryDsl, dsl::exists};
use diesel_async::RunQueryDsl;
use horse_graphql_api::{
    Actor, Schema, encode_household_id,
    node_id::{NodeKind, decode, encode},
};
use horse_postgres_common::{PgPool, schema::public::categories};
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, sync::Arc};
use uuid::Uuid;

use super::HouseholdContext;

#[derive(Clone, Copy)]
pub(super) enum ManagementTool {
    Categories,
    PaymentHints,
    BurdenDefaults,
    Transfer,
}

impl ManagementTool {
    pub(super) const ALL: [Self; 4] = [
        Self::Categories,
        Self::PaymentHints,
        Self::BurdenDefaults,
        Self::Transfer,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Categories => "manage_categories",
            Self::PaymentHints => "manage_payment_hints",
            Self::BurdenDefaults => "manage_burden_defaults",
            Self::Transfer => "create_transfer",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let uuid = json!({"type":"string","format":"uuid"});
        let node = json!({"type":"string","minLength":1,"maxLength":100,"description":"ID returned by get_household_context, or its UUID."});
        let (description, properties, required, destructive, idempotent) = match self {
            Self::Categories => (
                "Create, rename, archive, or restore a category using the same household permissions as Horse Web. Archiving hides the category from new selections without deleting purchase history. Show the exact category and change to the user before applying it.",
                json!({
                    "household_id": uuid,
                    "action": {"type":"string","enum":["create","rename","archive","restore"]},
                    "name": {"type":"string","minLength":1,"maxLength":80,"description":"Required when creating or renaming."},
                    "category_id": node,
                    "parent_category_id": node,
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
                "Set owner-managed default expense weights effective from the requested Japan calendar date. Replaces the default at that date; does not rewrite the recorded allocations of existing purchases. Confirm the date and all member weights before applying.",
                json!({
                    "household_id": uuid,
                    "effective_from": {"type":"string","format":"date"},
                    "allocations": {
                        "type":"array","minItems":1,"maxItems":100,
                        "items":{"type":"object","required":["member_id","weight"],
                        "properties":{"member_id":node,"weight":{"type":"integer","minimum":1,"maximum":i32::MAX}},
                        "additionalProperties":false}
                    }
                }),
                json!(["household_id", "effective_from", "allocations"]),
                true,
                false,
            ),
            Self::Transfer => (
                "Record money that was already transferred. Does not move money or schedule a payment. Confirm the household, participants, actual timestamp, yen amount, and whether this was a shared deposit, a settlement transfer, or a gift. Settlement transfers affect unsettled balances. Gifts do not. personal_transfer is an alias for settlement_transfer. Reuse the same idempotency_key for the same real transfer.",
                json!({
                    "household_id": uuid,
                    "kind":{"type":"string","enum":["shared_deposit","settlement_transfer","gift","personal_transfer"],"description":"Use settlement_transfer for personal payments toward household settlement. personal_transfer is a compatibility alias. Use gift only for transfers that should not affect settlement."},
                    "from_member_id":node,
                    "to_member_id":node,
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
        Tool::new(
            self.name(),
            description,
            Arc::new(object(json!({
                "type":"object",
                "properties":properties,
                "required":required,
                "additionalProperties":false
            }))),
        )
        .with_annotations(
            ToolAnnotations::new()
                .read_only(false)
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
    Archive {
        household_id: Uuid,
        category_id: String,
    },
    Restore {
        household_id: Uuid,
        category_id: String,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferArgs {
    household_id: Uuid,
    kind: TransferKind,
    from_member_id: String,
    to_member_id: Option<String>,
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
            run_burden_defaults(schema, households, arguments(input)?).await?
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

fn find_household(
    households: &[HouseholdContext],
    id: Uuid,
) -> Result<&HouseholdContext, ErrorData> {
    households
        .iter()
        .find(|household| household.household_id == id)
        .ok_or_else(|| invalid("Household not available. Call get_household_context first."))
}

fn checked_id(input: &str, kind: NodeKind) -> Result<Uuid, ErrorData> {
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

async fn run_graphql(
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

fn union_result(result: Value) -> Result<Value, ErrorData> {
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
    ... on MutationError { code }
  }
}";
const RENAME_CATEGORY: &str = "mutation($input: UpdateCategoryNameInput!) {
  result:updateCategoryName(input:$input) {
    __typename ... on UpdateCategoryNameSuccess { result { id name archived parentId } }
    ... on MutationError { code }
  }
}";
const ARCHIVE_CATEGORY: &str = "mutation($input: SetCategoryArchivedInput!) {
  result:setCategoryArchived(input:$input) {
    __typename ... on SetCategoryArchivedSuccess { result { id name archived parentId } }
    ... on MutationError { code }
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
    __typename ... on RecordTransferSuccess { result { id } }
    ... on MutationError { code }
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
    let outcome =
        union_result(run_graphql(schema, entry, document, json!({"input":data}), "result").await?)?;
    Ok(json!({"category":outcome["result"]}))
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
    Ok(json!({"record_id":id,"kind":args.kind,"recorded":true,"money_moved":false}))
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
    match args.kind {
        TransferKind::SharedDeposit => {
            if args.to_member_id.is_some() {
                return Err(invalid("A shared deposit has no receiving member."));
            }
            Ok((
                RECORD_DEPOSIT,
                json!({
                    "householdId":household_id,"memberId":from,"amountYen":amount,"occurredAt":at,"idempotencyKey":key,
                    "description":description.filter(|value| !value.is_empty()),
                }),
            ))
        }
        TransferKind::SettlementTransfer | TransferKind::Gift => {
            let to = member_id(args.to_member_id.as_deref().ok_or_else(|| {
                invalid("A settlement transfer or gift needs a receiving member.")
            })?)?;
            if from == to {
                return Err(invalid(
                    "The sending and receiving members must be different.",
                ));
            }
            let (kind, label) = match args.kind {
                TransferKind::Gift => ("GIFT", "贈与"),
                TransferKind::SettlementTransfer => ("ADVANCE", "精算"),
                TransferKind::SharedDeposit => unreachable!(),
            };
            Ok((
                RECORD_TRANSFER,
                json!({
                    "householdId":household_id,"fromMemberId":from,"toMemberId":to,"amountYen":amount,
                    "occurredAt":at,"idempotencyKey":key,"description":description.filter(|value| !value.is_empty()).unwrap_or(label),
                    "kind":kind,
                }),
            ))
        }
    }
}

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
}
