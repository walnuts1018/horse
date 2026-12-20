use std::sync::Arc;

use async_graphql::{InputType, Value as GraphqlValue};
use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bookkeeping_application::simple_purchase::EditPendingPurchase;
use cross_context_postgres::purchase_correction_approvals::{
    self as core, Actor, Error, MAX_PROPOSALS,
};
use horse_graphql_api::{
    encode_household_id,
    node_id::{self, NodeKind},
    purchase_mutations::{EditPendingPurchaseInput, parse_purchase_replacement},
};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal};

const LIST: &str = "list_purchase_correction_proposals";
const PREVIEW: &str = "preview_purchase_correction_proposals";
const APPLY: &str = "apply_purchase_correction_proposals";
const WITHDRAW: &str = "withdraw_purchase_correction_proposal";

pub(crate) const NAMES: [&str; 4] = [LIST, PREVIEW, APPLY, WITHDRAW];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListInput {
    household_id: String,
    limit: Option<usize>,
    after: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewInput {
    household_id: String,
    proposal_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyInput {
    household_id: String,
    preview_id: Uuid,
    proposal_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WithdrawInput {
    household_id: String,
    proposal_id: Uuid,
    expected_base_revision: i64,
    expected_current_revision: i64,
    confirmed: bool,
}

async fn withdraw(pool: &PgPool, actor: Actor, input: WithdrawInput) -> Result<Value, Error> {
    if !input.confirmed {
        return Err(Error::InvalidInput);
    }
    let result = core::withdraw(
        pool,
        actor,
        input.proposal_id,
        input.expected_base_revision,
        input.expected_current_revision,
    )
    .await?;
    Ok(json!({
        "proposal_id":input.proposal_id,
        "purchase_id":node_id::encode(NodeKind::Purchase, result.purchase_id).as_str(),
        "withdrawn_at":result.withdrawn_at,
        "status":"withdrawn",
    }))
}

fn decode_household(id: &str) -> Result<Uuid, Error> {
    Uuid::parse_str(id)
        .or_else(|_| node_id::decode(id, NodeKind::Household))
        .map_err(|_| Error::InvalidInput)
}

fn replacement(
    actor: Actor,
    purchase_id: Uuid,
    revision: i64,
    proposal_id: Uuid,
    mut proposed: Value,
) -> Option<EditPendingPurchase> {
    let proposed = proposed.as_object_mut()?;
    proposed.remove("webPatch");
    proposed.insert(
        "householdId".into(),
        json!(encode_household_id(actor.household_id).as_str()),
    );
    proposed.insert(
        "purchaseId".into(),
        json!(node_id::encode(NodeKind::Purchase, purchase_id).as_str()),
    );
    proposed.insert(
        "expectedRevision".into(),
        json!(i32::try_from(revision).ok()?),
    );
    proposed.insert(
        "idempotencyKey".into(),
        json!(format!("correction-proposal/{proposal_id}")),
    );
    let input = EditPendingPurchaseInput::parse(Some(
        GraphqlValue::from_json(Value::Object(proposed.clone())).ok()?,
    ))
    .ok()?;
    parse_purchase_replacement(actor.member_id, input).ok()
}

pub(crate) fn tools() -> impl Iterator<Item = Tool> {
    NAMES.into_iter().map(|name| {
        let mut properties = Map::from_iter([(
            "household_id".into(),
            json!({"type":"string","minLength":1,"maxLength":128}),
        )]);
        let mut required = vec!["household_id"];
        let description = match name {
            LIST => {
                properties.insert("limit".into(), json!({"type":"integer","minimum":1,"maximum":MAX_PROPOSALS}));
                properties.insert("after".into(), json!({"type":"string","format":"uuid"}));
                "List unapplied correction proposals for recorded purchases, excluding those made obsolete by a purchase merge. No changes are made."
            }
            WITHDRAW => {
                properties.insert("proposal_id".into(), json!({"type":"string","format":"uuid"}));
                properties.insert("expected_base_revision".into(), json!({"type":"integer","minimum":1}));
                properties.insert("expected_current_revision".into(), json!({"type":"integer","minimum":1}));
                properties.insert("confirmed".into(), json!({"const":true,"description":"Set true only after the user confirms the specific proposal in the MCP client."}));
                required.extend(["proposal_id","expected_base_revision","expected_current_revision","confirmed"]);
                "Withdraw one unapplied shared correction proposal, including stale or superseded proposals. Pass its ID, base_revision, and current_revision from list_purchase_correction_proposals and obtain explicit approval in the MCP client. Does not change a purchase, its adjustments, or settlement, and cannot undo an applied proposal."
            }
            PREVIEW | APPLY => {
                properties.insert("proposal_ids".into(), json!({
                    "type":"array","minItems":1,"maxItems":MAX_PROPOSALS,"uniqueItems":true,
                    "items":{"type":"string","format":"uuid"},
                }));
                required.push("proposal_ids");
                if name == APPLY {
                    properties.insert("preview_id".into(), json!({"type":"string","format":"uuid"}));
                    required.push("preview_id");
                    "Apply the exact selected proposals from a current preview, atomically. Obtain explicit approval in the MCP client first. Invalid, stale, or conflicting selections apply nothing."
                } else {
                    "Preview totals, timestamps, and settlement changes for a selection of recorded-purchase correction proposals. Show this result to the user before any apply call."
                }
            }
            _ => unreachable!(),
        };
        Tool::new(name, description, Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("additionalProperties".into(), json!(false)),
            ("required".into(), json!(required)),
            ("properties".into(), Value::Object(properties)),
        ])))
        .with_annotations(ToolAnnotations::new()
            .read_only(!matches!(name, APPLY | WITHDRAW))
            .destructive(matches!(name, APPLY | WITHDRAW))
            .idempotent(name != PREVIEW)
            .open_world(false))
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(), json!([{"type":"oauth2", "scopes":[]}]),
        )])))
    })
}

pub(crate) async fn mcp(
    pool: &PgPool,
    name: &str,
    args: Option<Map<String, Value>>,
    membership: impl FnOnce(Uuid) -> Option<Uuid>,
) -> Result<CallToolResult, ErrorData> {
    let input = Value::Object(args.unwrap_or_default());
    let household = input
        .get("household_id")
        .and_then(Value::as_str)
        .ok_or(Error::InvalidInput)
        .and_then(decode_household)
        .map_err(mcp_error)?;
    let member_id = membership(household).ok_or_else(|| mcp_error(Error::Forbidden))?;
    let actor = Actor {
        household_id: household,
        member_id,
    };
    run(pool, actor, name, input)
        .await
        .map(CallToolResult::structured)
        .map_err(|error| match (name, error) {
            (WITHDRAW, Error::Conflict) => ErrorData::invalid_params(
                "The purchase or proposal changed. Reload the correction proposals before retrying.",
                Some(json!({"code":"WITHDRAW_CONFLICT"})),
            ),
            (_, error) => mcp_error(error),
        })
}

async fn run(pool: &PgPool, actor: Actor, name: &str, input: Value) -> Result<Value, Error> {
    match name {
        LIST => {
            let form =
                serde_json::from_value::<ListInput>(input).map_err(|_| Error::InvalidInput)?;
            result_json(
                core::list(pool, actor, form.limit.unwrap_or(MAX_PROPOSALS), form.after).await?,
            )
        }
        PREVIEW => {
            let form =
                serde_json::from_value::<PreviewInput>(input).map_err(|_| Error::InvalidInput)?;
            result_json(core::preview(pool, actor, form.proposal_ids, replacement).await?)
        }
        APPLY => {
            let form =
                serde_json::from_value::<ApplyInput>(input).map_err(|_| Error::InvalidInput)?;
            result_json(
                core::apply(pool, actor, form.preview_id, form.proposal_ids, replacement).await?,
            )
        }
        WITHDRAW => {
            let form =
                serde_json::from_value::<WithdrawInput>(input).map_err(|_| Error::InvalidInput)?;
            withdraw(pool, actor, form).await
        }
        _ => Err(Error::InvalidInput),
    }
}

fn result_json(result: impl serde::Serialize) -> Result<Value, Error> {
    let mut payload = serde_json::to_value(result).map_err(|_| Error::Persistence)?;
    for key in ["proposals", "conflicts", "changes"] {
        if let Some(rows) = payload.get_mut(key).and_then(Value::as_array_mut) {
            for row in rows {
                if let Some(value) = row["purchase_id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                {
                    row["purchase_id"] = json!(node_id::encode(NodeKind::Purchase, value).as_str());
                }
                if let Some(value) = row["proposed"]["cancelledItem"]["id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                {
                    row["proposed"]["cancelledItem"]["id"] =
                        json!(node_id::encode(NodeKind::PurchaseItem, value).as_str());
                }
            }
        }
    }
    Ok(payload)
}

fn mcp_error(error: Error) -> ErrorData {
    match error {
        Error::InvalidInput => ErrorData::invalid_params(
            "Check the household ID, proposal IDs, and preview.",
            Some(json!({"code":"INVALID_INPUT"})),
        ),
        Error::Forbidden => ErrorData::invalid_params(
            "The selected proposals are unavailable in this household.",
            Some(json!({"code":"UNAVAILABLE"})),
        ),
        Error::Conflict => ErrorData::invalid_params(
            "The selection or settlement changed. No corrections were applied. Obtain a new preview.",
            Some(json!({"code":"PREVIEW_CONFLICT"})),
        ),
        Error::Persistence => {
            ErrorData::internal_error("Could not process the correction proposals.", None)
        }
    }
}

pub(crate) async fn list_web(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<ListInput>,
) -> Response {
    web_response(
        async {
            let actor = Actor {
                household_id: decode_household(&input.household_id)?,
                member_id: principal.member_id,
            };
            result_json(
                core::list(
                    &state.pool,
                    actor,
                    input.limit.unwrap_or(MAX_PROPOSALS),
                    input.after,
                )
                .await?,
            )
        }
        .await,
    )
}

pub(crate) async fn preview_web(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<PreviewInput>,
) -> Response {
    web_response(
        async {
            let actor = Actor {
                household_id: decode_household(&input.household_id)?,
                member_id: principal.member_id,
            };
            result_json(core::preview(&state.pool, actor, input.proposal_ids, replacement).await?)
        }
        .await,
    )
}

pub(crate) async fn apply_web(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<ApplyInput>,
) -> Response {
    web_response(
        async {
            let actor = Actor {
                household_id: decode_household(&input.household_id)?,
                member_id: principal.member_id,
            };
            result_json(
                core::apply(
                    &state.pool,
                    actor,
                    input.preview_id,
                    input.proposal_ids,
                    replacement,
                )
                .await?,
            )
        }
        .await,
    )
}

pub(crate) async fn withdraw_web(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(input): Json<WithdrawInput>,
) -> Response {
    web_response(
        async {
            let actor = Actor {
                household_id: decode_household(&input.household_id)?,
                member_id: principal.member_id,
            };
            withdraw(&state.pool, actor, input).await
        }
        .await,
    )
}

fn web_response(result: Result<Value, Error>) -> Response {
    let mut response = match result {
        Ok(result) => Json(result).into_response(),
        Err(error) => {
            let (status, message) = match error {
                Error::InvalidInput => (
                    StatusCode::BAD_REQUEST,
                    "選択した訂正提案を確認してください。",
                ),
                Error::Forbidden => (StatusCode::NOT_FOUND, "訂正提案が見つかりません。"),
                Error::Conflict => (
                    StatusCode::CONFLICT,
                    "訂正内容または精算額が変わりました。もう一度確認してください。",
                ),
                Error::Persistence => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "訂正提案を処理できませんでした。",
                ),
            };
            (status, Json(json!({"error": message}))).into_response()
        }
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("static header"),
    );
    response
}

#[cfg(test)]
#[path = "purchase_correction_approvals_db_test.rs"]
mod tests;
