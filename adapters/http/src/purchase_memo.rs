use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use evidence_postgres::{
    document_memos::{Error, Memo},
    purchase_memos,
};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal, decode_relay_uuid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Update {
    expected_revision: i32,
    text: String,
}

pub(super) async fn read(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    respond(purchase_memos::read(&state.pool, purchase_id, principal.member_id).await)
}

pub(super) async fn update(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(form): Json<Update>,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    respond(
        purchase_memos::update(
            &state.pool,
            purchase_id,
            principal.member_id,
            form.expected_revision,
            form.text,
        )
        .await,
    )
}

fn respond(result: Result<Memo, Error>) -> Response {
    let response = match result {
        Ok(memo) => Json(memo.json()).into_response(),
        Err(Error::Invalid) => StatusCode::BAD_REQUEST.into_response(),
        Err(Error::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(Error::Conflict) => StatusCode::CONFLICT.into_response(),
        Err(Error::Unavailable | Error::Database(_)) => {
            tracing::warn!("Purchase memo storage is unavailable");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    };
    ([(header::CACHE_CONTROL, "private, no-store")], response).into_response()
}

pub(super) const MCP_UPDATE: &str = "update_purchase_memo";

pub(super) fn mcp_tool() -> Tool {
    let schema = Map::from_iter([
        ("type".to_owned(), json!("object")),
        (
            "properties".to_owned(),
            json!({
                "household_id": {"type":"string","format":"uuid"},
                "purchase_id": {"type":"string","minLength":1,"maxLength":100,"description":"Purchase ID from get_purchase or search_purchases. If merged, use the surviving purchase ID."},
                "expected_revision": {"type":"integer","minimum":0,"maximum":i32::MAX,"description":"Memo revision from get_purchase with include_memo:true; not the purchase revision."},
                "text": {"type":"string","maxLength":purchase_memos::MAX_LENGTH,"description":"New memo text. An empty string clears the memo."}
            }),
        ),
        (
            "required".to_owned(),
            json!(["household_id", "purchase_id", "expected_revision", "text"]),
        ),
        ("additionalProperties".to_owned(), json!(false)),
    ]);
    Tool::new(
        MCP_UPDATE,
        "Edit the memo attached to the purchase itself, not an evidence memo or accounting field. Show the new text or planned removal to the user first. To get the exact memo revision, use get_purchase with include_memo:true.",
        Arc::new(schema),
    )
    .with_annotations(
        ToolAnnotations::new()
            .read_only(false)
            .destructive(true)
            .idempotent(false)
            .open_world(false),
    )
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".to_owned(),
        json!([{"type":"oauth2","scopes":[]}]),
    )])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpUpdate {
    household_id: Uuid,
    purchase_id: String,
    expected_revision: i32,
    text: String,
}

pub(super) async fn mcp_update(
    pool: &PgPool,
    arguments: Option<Map<String, Value>>,
    actor_for: impl FnOnce(Uuid) -> Option<Uuid>,
) -> Result<CallToolResult, ErrorData> {
    let update: McpUpdate = serde_json::from_value(Value::Object(arguments.unwrap_or_default()))
        .map_err(|_| ErrorData::invalid_params("Use the fields in the tool schema.", None))?;
    let actor = actor_for(update.household_id).ok_or_else(|| mcp_error(Error::NotFound))?;
    let id = decode_relay_uuid(&update.purchase_id, "Purchase")
        .or_else(|| Uuid::parse_str(&update.purchase_id).ok())
        .ok_or_else(|| ErrorData::invalid_params("Use a valid purchase_id.", None))?;
    let memo = purchase_memos::update_in_household(
        pool,
        id,
        actor,
        update.household_id,
        update.expected_revision,
        update.text,
    )
    .await
    .map_err(mcp_error)?;
    Ok(CallToolResult::structured(
        json!({"purchase_memo": mcp_payload(memo)}),
    ))
}

pub(super) async fn mcp_read(
    pool: &PgPool,
    purchase: Uuid,
    actor: Uuid,
    household: Uuid,
) -> Result<Value, ErrorData> {
    purchase_memos::read_in_household(pool, purchase, actor, household)
        .await
        .map(mcp_payload)
        .map_err(mcp_error)
}

fn mcp_payload(memo: Memo) -> Value {
    json!({
        "text": memo.text,
        "revision": memo.revision,
        "editable": memo.editable,
        "max_length": memo.max_length,
    })
}

fn mcp_error(error: Error) -> ErrorData {
    let (code, message) = match error {
        Error::Invalid => (
            "INVALID_MEMO",
            "Use a valid memo revision and text within the length shown in get_purchase.",
        ),
        Error::NotFound => (
            "PURCHASE_UNAVAILABLE",
            "The purchase is unavailable in this household. If it was merged, check get_purchase for the surviving ID.",
        ),
        Error::Conflict => (
            "STALE_MEMO",
            "The purchase memo changed. Read it again with get_purchase and confirm the change before retrying.",
        ),
        Error::Unavailable | Error::Database(_) => {
            tracing::warn!("MCP purchase memo storage is unavailable");
            return ErrorData::internal_error("Purchase memo storage is unavailable.", None);
        }
    };
    ErrorData::invalid_params(message, Some(json!({"code": code})))
}

#[cfg(test)]
#[path = "purchase_memo_db_test.rs"]
mod tests;
