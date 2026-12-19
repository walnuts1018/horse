use std::sync::Arc;

use chrono::{DateTime, Utc};
use cross_context_postgres::shared_deposit_revisions::{
    self as deposits, Change, Error, Replacement, Revise, Search, SharedDeposit,
};
use horse_graphql_api::node_id::{NodeKind, decode};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, Content, MetaObject, Tool, ToolAnnotations},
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
    let mut properties = Map::from_iter([
        ("household_id".into(), uuid.clone()),
        (
            "kind".into(),
            json!({"const":"shared_deposit","description":"Currently only direct shared-account deposits are supported here. Legacy funding journal entries, gifts, and settlement transfers are not direct deposits."}),
        ),
    ]);
    let mut required = vec!["household_id", "kind"];
    let description = match name {
        SEARCH => {
            properties.extend([
                ("from_member_id".into(), member),
                ("amount_yen".into(), amount),
                ("from".into(), timestamp.clone()),
                ("before".into(), timestamp),
                ("include_cancelled".into(), json!({"type":"boolean","default":false})),
                ("limit".into(), json!({"type":"integer","minimum":1,"maximum":100,"default":50})),
                ("cursor".into(), json!({"type":"object","required":["occurred_at","transfer_id"],"properties":{"occurred_at":{"type":"string","format":"date-time"},"transfer_id":uuid},"additionalProperties":false})),
            ]);
            "Find recorded direct shared-account deposits in one household, including their current revision and optional note. Dates use an inclusive from and exclusive before. Pass next_cursor unchanged with the same filters to continue. This does not move money."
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
                    ("from_member_id".into(), member),
                    ("amount_yen".into(), amount),
                    ("occurred_at".into(), timestamp),
                    ("description".into(), json!({"type":["string","null"],"maxLength":200,"description":"The complete corrected note. If omitted or null, the previous note is cleared."})),
                ]);
                required.extend(["from_member_id", "amount_yen", "occurred_at"]);
                "Correct a recorded direct shared deposit. Use search_transfers to find the exact record and revision; confirm with the user before sending the complete replacement. Settlement recalculates from the corrected member, amount, and date. Does not move money."
            } else {
                "Cancel an erroneous direct shared deposit and remove it from settlement totals without erasing its history. Use search_transfers to find the exact record and revision, and confirm with the user before cancelling. Does not refund or move money."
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
    let command = match name {
        SEARCH => {
            let SearchArgs {
                household_id,
                kind: Kind::SharedDeposit,
                from_member_id,
                amount_yen,
                from,
                before,
                include_cancelled,
                limit,
                cursor,
            } = decode_args(arguments)?;
            let actor_id = actor(households, household_id)?;
            let limit = limit.unwrap_or(50);
            if !(1..=100).contains(&limit) {
                return Err(ErrorData::invalid_params(
                    "limit must be between 1 and 100",
                    None,
                ));
            }
            let records = deposits::search(
                pool,
                Search {
                    household_id,
                    actor_id,
                    member_id: from_member_id.as_deref().map(member_id).transpose()?,
                    amount_yen,
                    from,
                    to: before,
                    include_cancelled,
                    before: cursor.map(|cursor| (cursor.occurred_at, cursor.transfer_id)),
                    limit: limit + 1,
                },
            )
            .await;
            return Ok(match records {
                Ok(mut records) => {
                    let has_more = usize::try_from(limit).is_ok_and(|limit| records.len() > limit);
                    if has_more {
                        records.pop();
                    }
                    let next_cursor = has_more.then(|| records.last()).flatten().map(|record| {
                        json!({
                            "transfer_id":record.id, "occurred_at":record.occurred_at
                        })
                    });
                    CallToolResult::structured(json!({
                        "household_id":household_id,
                        "transfers":records.iter().map(transfer).collect::<Vec<_>>(),
                        "next_cursor":next_cursor
                    }))
                }
                Err(error) => failure(error),
            });
        }
        UPDATE => {
            let UpdateArgs {
                household_id,
                kind: Kind::SharedDeposit,
                transfer_id,
                expected_revision,
                reason,
                idempotency_key,
                from_member_id,
                amount_yen,
                occurred_at,
                description,
            } = decode_args(arguments)?;
            Revise {
                household_id,
                actor_id: actor(households, household_id)?,
                deposit_id: transfer_id,
                expected_revision,
                idempotency_key,
                reason,
                change: Change::Update(Replacement {
                    member_id: member_id(&from_member_id)?,
                    amount_yen,
                    occurred_at,
                    description,
                }),
            }
        }
        CANCEL => {
            let CancelArgs {
                household_id,
                kind: Kind::SharedDeposit,
                transfer_id,
                expected_revision,
                reason,
                idempotency_key,
            } = decode_args(arguments)?;
            Revise {
                household_id,
                actor_id: actor(households, household_id)?,
                deposit_id: transfer_id,
                expected_revision,
                idempotency_key,
                reason,
                change: Change::Cancel,
            }
        }
        _ => return Err(ErrorData::invalid_params("Unknown tool", None)),
    };
    let household_id = command.household_id;
    Ok(match deposits::revise(pool, command).await {
        Ok(result) => CallToolResult::structured(json!({
            "household_id":household_id,
            "transfer":transfer(&result.deposit),
            "replayed":result.replayed
        })),
        Err(error) => failure(error),
    })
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
        .map_err(|_| ErrorData::invalid_params("Invalid from_member_id", None))
}

fn failure(error: Error) -> CallToolResult {
    let (code, message) = match error {
        Error::InvalidInput => (
            "invalid_input",
            "Check the date, yen amount, and input lengths.",
        ),
        Error::NotFound => (
            "not_found",
            "The household, member, or direct shared deposit is unavailable.",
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
            tracing::error!(?error, "MCP shared deposit query failed");
            ("internal", "Shared deposits are temporarily unavailable.")
        }
        Error::Pool(error) => {
            tracing::error!(?error, "MCP shared deposit database pool is unavailable");
            ("internal", "Shared deposits are temporarily unavailable.")
        }
    };
    CallToolResult::error(vec![Content::text(format!("{code}: {message}"))])
}
