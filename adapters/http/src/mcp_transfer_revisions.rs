use std::sync::Arc;

use chrono::{DateTime, Utc};
use cross_context_postgres::personal_transfer_revisions as personal;
use cross_context_postgres::shared_deposit_revisions::{
    self as deposits, Change, Error, Replacement, Revise, Search, SharedDeposit,
};
use horse_graphql_api::node_id::{NodeKind, decode};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::HouseholdContext;

const SEARCH: &str = "search_transfers";
const UPDATE: &str = "update_transfer";
const CANCEL: &str = "cancel_transfer";

pub(super) fn contains(name: &str) -> bool {
    matches!(name, SEARCH | UPDATE | CANCEL)
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    [SEARCH, UPDATE, CANCEL].into_iter().map(tool)
}

fn tool(name: &'static str) -> Tool {
    let uuid = json!({"type":"string","format":"uuid"});
    let member = json!({"type":"string","minLength":1,"maxLength":100,"description":"Household member UUID or Member ID."});
    let timestamp = json!({"type":"string","format":"date-time","description":"Actual date and time with an explicit timezone."});
    let amount = json!({"type":"integer","minimum":1,"maximum":bookkeeping_domain::MAX_YEN});
    let kinds: &[&str] = if name == UPDATE {
        &["shared_deposit", "gift", "settlement_transfer"]
    } else {
        &["shared_deposit", "gift", "settlement_transfer", "repayment"]
    };
    let mut properties = Map::from_iter([
        ("household_id".into(), uuid.clone()),
        (
            "kind".into(),
            json!({"type":"string","enum":kinds,"description":"Original record kind; use the kind returned by search_transfers. Older personal_transfer records may appear as gift."}),
        ),
    ]);
    let mut required = vec!["household_id", "kind"];
    let description = match name {
        SEARCH => {
            properties.extend([
                ("from_member_id".into(), member.clone()),
                ("to_member_id".into(), member),
                ("amount_yen".into(), amount),
                ("from".into(), timestamp.clone()),
                ("before".into(), timestamp),
                ("include_cancelled".into(), json!({"type":"boolean","default":false})),
                ("limit".into(), json!({"type":"integer","minimum":1,"maximum":100,"default":50})),
                ("cursor".into(), json!({"type":"object","required":["occurred_at","transfer_id"],"properties":{"occurred_at":{"type":"string","format":"date-time"},"transfer_id":uuid},"additionalProperties":false})),
            ]);
            "Find recorded direct shared deposits, gifts, settlement transfers, or loan repayments in one household. The original kind identifies the record; effective_kind is its current settlement treatment. No prior gift is inferred to be a settlement transfer. Dates use an inclusive from and exclusive before. Pass next_cursor unchanged with the same filters to continue."
        }
        UPDATE | CANCEL => {
            properties.extend([
                ("transfer_id".into(), uuid),
                ("expected_revision".into(), json!({"type":"integer","minimum":1})),
                ("reason".into(), json!({"type":"string","minLength":1,"maxLength":200})),
                ("idempotency_key".into(), json!({"type":"string","minLength":1,"maxLength":200,"description":"Reuse the same key only for retries of this exact change."})),
            ]);
            required.extend([
                "transfer_id",
                "expected_revision",
                "reason",
                "idempotency_key",
            ]);
            if name == UPDATE {
                properties.extend([
                    ("from_member_id".into(), member.clone()),
                ("to_member_id".into(), member),
                    ("new_kind".into(), json!({"type":"string","enum":["gift","settlement_transfer"],"description":"Required for personal transfers. Explicitly choose whether this recording counts in settlement."})),
                    ("amount_yen".into(), amount),
                    ("occurred_at".into(), timestamp),
                    ("description".into(), json!({"type":["string","null"],"maxLength":200,"description":"The complete corrected note. If omitted or null, the previous note is cleared."})),
                ]);
                required.extend(["from_member_id", "amount_yen", "occurred_at"]);
                "Correct a recorded transfer, including changing an old gift to a settlement transfer. For gifts and settlements provide to_member_id and new_kind. Locate the exact record and revision with search_transfers and confirm the full replacement with the user. Does not change the original journal or move money."
            } else {
                "Cancel an erroneous recorded transfer or loan repayment without erasing the original journal. Unlink any matched statement line first. A cancelled repayment restores the outstanding loan balance and reverses any linked account entries. Locate the exact record and revision with search_transfers and confirm with the user. Does not refund or move money."
            }
        }
        _ => unreachable!(),
    };
    let schema = Map::from_iter([
        ("type".into(), json!("object")),
        ("properties".into(), Value::Object(properties)),
        ("required".into(), json!(required)),
        ("additionalProperties".into(), json!(false)),
    ]);
    Tool::new(name, description, Arc::new(schema))
        .with_annotations(
            ToolAnnotations::new()
                .read_only(name == SEARCH)
                .destructive(name != SEARCH)
                .idempotent(true)
                .open_world(false),
        )
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(),
            json!([{"type":"oauth2","scopes":[]}]),
        )])))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    SharedDeposit,
    Gift,
    SettlementTransfer,
    Repayment,
}

impl Kind {
    fn personal(self) -> Option<personal::Kind> {
        match self {
            Self::SharedDeposit => None,
            Self::Gift => Some(personal::Kind::Gift),
            Self::SettlementTransfer => Some(personal::Kind::Settlement),
            Self::Repayment => Some(personal::Kind::Repayment),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum NewPersonalKind {
    Gift,
    SettlementTransfer,
}

impl From<NewPersonalKind> for personal::Kind {
    fn from(kind: NewPersonalKind) -> Self {
        match kind {
            NewPersonalKind::Gift => Self::Gift,
            NewPersonalKind::SettlementTransfer => Self::Settlement,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    occurred_at: DateTime<Utc>,
    transfer_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    household_id: Uuid,
    kind: Kind,
    from_member_id: Option<String>,
    to_member_id: Option<String>,
    amount_yen: Option<i64>,
    from: Option<DateTime<Utc>>,
    before: Option<DateTime<Utc>>,
    #[serde(default)]
    include_cancelled: bool,
    limit: Option<i64>,
    cursor: Option<Cursor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    household_id: Uuid,
    kind: Kind,
    transfer_id: Uuid,
    expected_revision: i64,
    reason: String,
    idempotency_key: String,
    from_member_id: String,
    to_member_id: Option<String>,
    new_kind: Option<NewPersonalKind>,
    amount_yen: i64,
    occurred_at: DateTime<Utc>,
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelArgs {
    household_id: Uuid,
    kind: Kind,
    transfer_id: Uuid,
    expected_revision: i64,
    reason: String,
    idempotency_key: String,
}

pub(super) async fn execute(
    pool: &PgPool,
    households: &[HouseholdContext],
    name: &str,
    arguments: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    match name {
        SEARCH => {
            let args: SearchArgs = decode_args(arguments)?;
            let actor_id = actor(households, args.household_id)?;
            let limit = args.limit.unwrap_or(50);
            if !(1..=100).contains(&limit) {
                return Err(ErrorData::invalid_params(
                    "limit must be between 1 and 100",
                    None,
                ));
            }
            let from_member_id = args.from_member_id.as_deref().map(member_id).transpose()?;
            let to_member_id = args.to_member_id.as_deref().map(member_id).transpose()?;
            let before = args
                .cursor
                .map(|cursor| (cursor.occurred_at, cursor.transfer_id));
            let records = if let Some(original_kind) = args.kind.personal() {
                personal::search(
                    pool,
                    personal::Search {
                        household_id: args.household_id,
                        actor_id,
                        original_kind,
                        from_member_id,
                        to_member_id,
                        amount_yen: args.amount_yen,
                        from: args.from,
                        to: args.before,
                        include_cancelled: args.include_cancelled,
                        before,
                        limit: limit + 1,
                    },
                )
                .await
                .map(|items| items.iter().map(personal_transfer).collect())
                .map_err(personal_failure)
            } else {
                if to_member_id.is_some() {
                    return Err(ErrorData::invalid_params(
                        "A shared deposit has no receiving member.",
                        None,
                    ));
                }
                deposits::search(
                    pool,
                    Search {
                        household_id: args.household_id,
                        actor_id,
                        member_id: from_member_id,
                        amount_yen: args.amount_yen,
                        from: args.from,
                        to: args.before,
                        include_cancelled: args.include_cancelled,
                        before,
                        limit: limit + 1,
                    },
                )
                .await
                .map(|items| items.iter().map(transfer).collect())
                .map_err(failure)
            };
            Ok(list_result(args.household_id, limit, records))
        }
        UPDATE => {
            let args: UpdateArgs = decode_args(arguments)?;
            let actor_id = actor(households, args.household_id)?;
            let from_member_id = member_id(&args.from_member_id)?;
            if let Some(original_kind) = args.kind.personal() {
                let to_member_id = args
                    .to_member_id
                    .as_deref()
                    .map(member_id)
                    .transpose()?
                    .ok_or_else(|| {
                        ErrorData::invalid_params("A personal transfer needs to_member_id.", None)
                    })?;
                let kind = args.new_kind.map(Into::into).ok_or_else(|| {
                    ErrorData::invalid_params(
                        "Select gift or settlement_transfer as new_kind.",
                        None,
                    )
                })?;
                return Ok(personal_revision_result(
                    pool,
                    personal::Revise {
                        household_id: args.household_id,
                        actor_id,
                        original_kind: Some(original_kind),
                        transfer_id: args.transfer_id,
                        expected_revision: args.expected_revision,
                        reason: args.reason,
                        idempotency_key: args.idempotency_key,
                        change: personal::Change::Update(personal::Replacement {
                            kind,
                            from_member_id,
                            to_member_id,
                            amount_yen: args.amount_yen,
                            occurred_at: args.occurred_at,
                            description: args.description.unwrap_or_default(),
                        }),
                    },
                )
                .await);
            }
            if args.to_member_id.is_some() || args.new_kind.is_some() {
                return Err(ErrorData::invalid_params(
                    "A shared deposit cannot have to_member_id or new_kind.",
                    None,
                ));
            }
            Ok(deposit_revision_result(
                pool,
                Revise {
                    household_id: args.household_id,
                    actor_id,
                    deposit_id: args.transfer_id,
                    expected_revision: args.expected_revision,
                    idempotency_key: args.idempotency_key,
                    reason: args.reason,
                    change: Change::Update(Replacement {
                        member_id: from_member_id,
                        amount_yen: args.amount_yen,
                        occurred_at: args.occurred_at,
                        description: args.description,
                    }),
                },
            )
            .await)
        }
        CANCEL => {
            let args: CancelArgs = decode_args(arguments)?;
            let actor_id = actor(households, args.household_id)?;
            if let Some(original_kind) = args.kind.personal() {
                return Ok(personal_revision_result(
                    pool,
                    personal::Revise {
                        household_id: args.household_id,
                        actor_id,
                        original_kind: Some(original_kind),
                        transfer_id: args.transfer_id,
                        expected_revision: args.expected_revision,
                        reason: args.reason,
                        idempotency_key: args.idempotency_key,
                        change: personal::Change::Cancel,
                    },
                )
                .await);
            }
            Ok(deposit_revision_result(
                pool,
                Revise {
                    household_id: args.household_id,
                    actor_id,
                    deposit_id: args.transfer_id,
                    expected_revision: args.expected_revision,
                    idempotency_key: args.idempotency_key,
                    reason: args.reason,
                    change: Change::Cancel,
                },
            )
            .await)
        }
        _ => Err(ErrorData::invalid_params("Unknown tool", None)),
    }
}

fn list_result(
    household_id: Uuid,
    limit: i64,
    records: Result<Vec<Value>, CallToolResult>,
) -> CallToolResult {
    match records {
        Ok(mut records) => {
            let has_more = usize::try_from(limit).is_ok_and(|limit| records.len() > limit);
            if has_more {
                records.pop();
            }
            let next_cursor = records.last().filter(|_| has_more).map(|record| {
                json!({
                    "transfer_id":record["transfer_id"], "occurred_at":record["occurred_at"],
                })
            });
            CallToolResult::structured(json!({
                "household_id":household_id, "transfers":records, "next_cursor":next_cursor
            }))
        }
        Err(error) => error,
    }
}

async fn deposit_revision_result(pool: &PgPool, command: Revise) -> CallToolResult {
    let household_id = command.household_id;
    match deposits::revise(pool, command).await {
        Ok(result) => CallToolResult::structured(json!({
            "household_id":household_id, "transfer":transfer(&result.deposit), "replayed":result.replayed
        })),
        Err(error) => failure(error),
    }
}

async fn personal_revision_result(pool: &PgPool, command: personal::Revise) -> CallToolResult {
    let household_id = command.household_id;
    match personal::revise(pool, command).await {
        Ok(result) => CallToolResult::structured(json!({
            "household_id":household_id, "transfer":personal_transfer(&result.transfer), "replayed":result.replayed
        })),
        Err(error) => personal_failure(error),
    }
}

fn personal_transfer(value: &personal::PersonalTransfer) -> Value {
    let name = |kind: &str| match kind {
        "GIFT" => "gift",
        "ADVANCE" => "settlement_transfer",
        "REPAYMENT" => "repayment",
        _ => "unknown",
    };
    json!({
        "kind":name(&value.original_kind),
        "effective_kind":name(&value.kind),
        "transfer_id":value.id,
        "revision":value.revision,
        "state":value.state,
        "editable":value.editable && value.state == "active" && value.original_kind != "REPAYMENT",
        "cancellable":value.editable && value.state == "active",
        "matched":value.matched,
        "loan_id":value.loan_id,
        "from_member_id":value.from_member_id,
        "to_member_id":value.to_member_id,
        "amount_yen":value.amount_yen,
        "occurred_at":value.occurred_at,
        "description":value.description,
    })
}

fn personal_failure(error: personal::Error) -> CallToolResult {
    let error = match error {
        personal::Error::InvalidInput => Error::InvalidInput,
        personal::Error::NotFound => Error::NotFound,
        personal::Error::Conflict => Error::Conflict,
        personal::Error::ClosedPeriod => Error::ClosedPeriod,
        personal::Error::Database(error) => Error::Database(error),
        personal::Error::Pool(error) => Error::Pool(error),
        personal::Error::Matched => {
            return CallToolResult::error(vec![ContentBlock::text(
                "matched: Unlink the reconciled statement line before trying to cancel the repayment.",
            )]);
        }
        personal::Error::InvalidJournal => {
            return CallToolResult::error(vec![ContentBlock::text(
                "invalid_journal: The original repayment journal is missing or unbalanced and cannot be reversed.",
            )]);
        }
        personal::Error::Unsupported => {
            return CallToolResult::error(vec![ContentBlock::text(
                "unsupported: This transfer is linked to an account or pool, or is not a normally confirmed transfer. Its journal cannot be revised here.",
            )]);
        }
    };
    failure(error)
}

fn transfer(value: &SharedDeposit) -> Value {
    json!({
        "kind":"shared_deposit",
        "transfer_id":value.id,
        "revision":value.revision,
        "state":value.state,
        "from_member_id":value.member_id,
        "amount_yen":value.amount_yen,
        "occurred_at":value.occurred_at,
        "description":value.description,
    })
}

fn actor(households: &[HouseholdContext], id: Uuid) -> Result<Uuid, ErrorData> {
    households
        .iter()
        .find(|household| household.household_id == id)
        .map(|household| household.actor_id)
        .ok_or_else(|| ErrorData::invalid_params("Household is not available", None))
}

fn decode_args<T: DeserializeOwned>(arguments: Option<Map<String, Value>>) -> Result<T, ErrorData> {
    serde_json::from_value(Value::Object(arguments.unwrap_or_default()))
        .map_err(|error| ErrorData::invalid_params(error.to_string(), None))
}

fn member_id(value: &str) -> Result<Uuid, ErrorData> {
    Uuid::parse_str(value)
        .or_else(|_| decode(value, NodeKind::Member))
        .map_err(|_| ErrorData::invalid_params("Invalid member ID", None))
}

fn failure(error: Error) -> CallToolResult {
    let (code, message) = match error {
        Error::InvalidInput => (
            "invalid_input",
            "Check the date, yen amount, and input lengths.",
        ),
        Error::NotFound => (
            "not_found",
            "The household, member, or transfer is unavailable.",
        ),
        Error::Conflict => (
            "conflict",
            "Search for the record again; the revision no longer matches or this request key was used for a different change.",
        ),
        Error::ClosedPeriod => (
            "closed_period",
            "The existing or corrected date is in a locked period.",
        ),
        Error::Database(error) => {
            tracing::error!(?error, "MCP transfer records query failed");
            ("internal", "Transfer records are temporarily unavailable.")
        }
        Error::Pool(error) => {
            tracing::error!(?error, "MCP shared deposit database pool is unavailable");
            ("internal", "Transfer records are temporarily unavailable.")
        }
    };
    CallToolResult::error(vec![ContentBlock::text(format!("{code}: {message}"))])
}
