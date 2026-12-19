use std::sync::Arc;

use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use evidence_postgres::receipt_uploads::{self, Error, ReceiptSpecification};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use url::Url;
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor};
use crate::{ApiState, delete_unreferenced_object, document_mime};

pub(super) const NAME: &str = "prepare_receipt_upload";
pub(crate) const PATH: &str = "/uploads/mcp-receipt";
const SCHEME: &str = "HorseUpload";
const MAX_BYTES: i32 = 20 << 20;
const MEDIA_TYPES: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];
// バイナリを検査してから保存するため、同時に保持する画像数を制限する。
static UPLOADS: Semaphore = Semaphore::const_new(4);

pub(super) fn tool() -> Tool {
    Tool::new(
        NAME,
        "Request a one-time receipt upload. Send raw image bytes with the returned PUT URL and headers. A successful PUT returns JSON with document_id. Pass that ID to attach_purchase_evidence for an existing purchase or to create_purchase or register_evidence. Requires an HTTP-capable client. Do not include the upload credential in chat.",
        Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("required".into(), json!(["household_id", "file_name", "content_type", "byte_length"])),
            ("additionalProperties".into(), json!(false)),
            ("properties".into(), json!({
                "household_id": {"type":"string", "format":"uuid"},
                "file_name": {"type":"string", "minLength":1, "maxLength":255},
                "content_type": {"type":"string", "enum":MEDIA_TYPES},
                "byte_length": {"type":"integer", "minimum":1, "maximum":MAX_BYTES}
            })),
        ])),
    )
    .with_annotations(
        ToolAnnotations::new()
            .read_only(false)
            .destructive(false)
            .idempotent(false)
            .open_world(false),
    )
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{"type":"oauth2", "scopes":[]}]),
    )])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    household_id: Uuid,
    file_name: String,
    content_type: String,
    byte_length: i32,
}

pub(super) async fn prepare(
    pool: &PgPool,
    origin: &Url,
    actor: &VerifiedMcpActor,
    households: &[HouseholdContext],
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input: Input = serde_json::from_value(Value::Object(args.unwrap_or_default()))
        .map_err(|_| ErrorData::invalid_params("Provide valid receipt upload metadata.", None))?;
    let name = input.file_name.trim();
    if name.is_empty()
        || name.chars().count() > 255
        || name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
        || !MEDIA_TYPES.contains(&input.content_type.as_str())
        || !(1..=MAX_BYTES).contains(&input.byte_length)
    {
        return Err(ErrorData::invalid_params(
            "Supply a file name and a JPEG, PNG, or WebP receipt of at most 20 MiB.",
            None,
        ));
    }
    let member_id = households
        .iter()
        .find(|entry| entry.household_id == input.household_id)
        .map(|entry| entry.actor_id)
        .ok_or_else(|| mcp_error(Error::Denied))?;
    let token = Uuid::new_v4().simple().to_string();
    let expires_at = receipt_uploads::issue(
        pool,
        input.household_id,
        member_id,
        &actor.0,
        &token_digest(&token),
        ReceiptSpecification {
            file_name: name,
            media_type: &input.content_type,
            byte_length: input.byte_length,
        },
    )
    .await
    .map_err(mcp_error)?;
    let upload_url = origin
        .join(PATH)
        .map_err(|_| ErrorData::internal_error("Receipt upload URL is not configured.", None))?;
    Ok(CallToolResult::structured(json!({
        "upload_url": upload_url.as_str(),
        "method": "PUT",
        "headers": {
            "Authorization": format!("{SCHEME} {token}"),
            "Content-Type": input.content_type,
        },
        "expires_at": expires_at,
        "put_response": {"success_statuses": [200, 201], "document_id_field": "document_id"},
    })))
}

fn mcp_error(error: Error) -> ErrorData {
    match error {
        Error::Denied => ErrorData::invalid_params(
            "Receipt upload is unavailable for this user or household.",
            None,
        ),
        Error::TooMany => ErrorData::invalid_params(
            "Use the existing receipt upload permissions or wait for them to expire.",
            None,
        ),
        _ => {
            tracing::warn!(?error, "Unable to prepare a receipt upload");
            ErrorData::internal_error("Receipt upload is unavailable.", None)
        }
    }
}

fn token_digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn credential(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case(SCHEME)
        || token.len() != 32
        || !token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    Some(token_digest(token))
}

pub(crate) async fn upload(State(state): State<ApiState>, request: Request) -> Response {
    let mut response = receive(&state, request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn receive(state: &ApiState, request: Request) -> Response {
    let Some(digest) = credential(request.headers()) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let spec = match receipt_uploads::lookup(&state.pool, &digest).await {
        Ok(spec) => spec,
        Err(error) => return http_error(error),
    };
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        != Some(spec.media_type.as_str())
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let Some(store) = &state.config.object_store else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok(_permit) = UPLOADS.try_acquire() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let size = spec.byte_length as usize;
    let Ok(data) = to_bytes(request.into_body(), size).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    if data.len() != size {
        return (StatusCode::BAD_REQUEST, "unexpected receipt size").into_response();
    }
    if document_mime("", &spec.media_type, &data) != Some(spec.media_type.as_str()) {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let grant = match receipt_uploads::claim(&state.pool, &digest).await {
        Ok(grant) => grant,
        Err(error) => return http_error(error),
    };
    let (object_key, sha256) = match store
        .put(grant.household_id, &grant.media_type, &data)
        .await
    {
        Ok(stored) => stored,
        Err(error) => {
            tracing::warn!(?error, "Receipt object storage write failed");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    match receipt_uploads::register(&state.pool, grant, object_key.clone(), sha256).await {
        Ok(document) => {
            if document.duplicate {
                delete_unreferenced_object(&state.pool, store, &object_key).await;
            }
            (
                if document.duplicate {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                },
                Json(json!({"document_id": document.document_id, "duplicate": document.duplicate})),
            )
                .into_response()
        }
        Err(error) => {
            delete_unreferenced_object(&state.pool, store, &object_key).await;
            http_error(error)
        }
    }
}

fn http_error(error: Error) -> Response {
    match error {
        Error::Denied => StatusCode::UNAUTHORIZED.into_response(),
        _ => {
            tracing::warn!(?error, "Receipt upload persistence failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
#[path = "mcp_receipt_upload_db_test.rs"]
mod tests;
