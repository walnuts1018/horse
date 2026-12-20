use std::sync::Arc;

use axum::{
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use evidence_postgres::document_downloads::{
    self, Download, Endpoint, Error, ExportFormat, Target,
};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;
use url::Url;
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor, file_credentials};
use crate::{ApiState, household_export, serve_document_content};

pub(super) const NAME: &str = "prepare_document_download";
pub(super) const EXPORT_NAME: &str = "prepare_household_export";
pub(crate) const PATH: &str = "/documents/mcp-download";
pub(crate) const EXPORT_PATH: &str = "/exports/mcp-download";
const SCHEME: &str = "HorseDownload";
// 添付の取得はファイル全体をメモリに保持するため、同時取得数を制限する。
static DOCUMENT_DOWNLOADS: Semaphore = Semaphore::const_new(4);

pub(super) fn tool() -> Tool {
    Tool::new(
        NAME,
        "Prepare a one-time download of an existing evidence document. Use the returned GET URL and Authorization header exactly once before expiry. Do not expose the credential in chat, logs, or other tools. The file bytes come from the HTTP response, not this tool.",
        Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("required".into(), json!(["household_id", "document_id"])),
            ("additionalProperties".into(), json!(false)),
            (
                "properties".into(),
                json!({
                    "household_id": {"type": "string", "format": "uuid"},
                    "document_id": {"type": "string", "format": "uuid"},
                }),
            ),
        ])),
    )
    .with_annotations(download_annotations())
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{"type":"oauth2", "scopes":[]}]),
    )])))
}

pub(super) fn export_tool() -> Tool {
    Tool::new(
        EXPORT_NAME,
        "Prepare a CSV or JSON export of one household. Only its current owner can export it. Confirm the household and format with the user. Use the returned GET URL and Authorization header exactly once before expiry. Do not expose the download credential in chat or logs.",
        Arc::new(Map::from_iter([
            ("type".into(), json!("object")),
            ("required".into(), json!(["household_id", "format"])),
            ("additionalProperties".into(), json!(false)),
            (
                "properties".into(),
                json!({
                    "household_id": {"type": "string", "format": "uuid"},
                    "format": {"type": "string", "enum": ["csv", "json"]},
                }),
            ),
        ])),
    )
    .with_annotations(download_annotations())
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{"type":"oauth2", "scopes":[]}]),
    )])))
}

fn download_annotations() -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(true)
        .idempotent(false)
        .open_world(false)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    household_id: Uuid,
    format: household_export::Format,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    household_id: Uuid,
    document_id: Uuid,
}

pub(super) async fn prepare(
    pool: &PgPool,
    origin: &Url,
    actor: &VerifiedMcpActor,
    households: &[HouseholdContext],
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input: Input = serde_json::from_value(Value::Object(args.unwrap_or_default()))
        .map_err(|_| ErrorData::invalid_params("Provide household_id and document_id.", None))?;
    let (url, authorization, expires_at) = issue(
        pool,
        origin,
        actor,
        households,
        input.household_id,
        Target::Document(input.document_id),
        PATH,
    )
    .await?;
    Ok(CallToolResult::structured(json!({
        "document_id": input.document_id,
        "download_url": url.as_str(),
        "method": "GET",
        "headers": {"Authorization": authorization},
        "expires_at": expires_at,
    })))
}

pub(super) async fn prepare_export(
    pool: &PgPool,
    origin: &Url,
    actor: &VerifiedMcpActor,
    households: &[HouseholdContext],
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input: ExportInput = serde_json::from_value(Value::Object(args.unwrap_or_default()))
        .map_err(|_| {
            ErrorData::invalid_params("Provide household_id and format (csv or json).", None)
        })?;
    let format = match input.format {
        household_export::Format::Csv => ExportFormat::Csv,
        household_export::Format::Json => ExportFormat::Json,
    };
    let (url, authorization, expires_at) = issue(
        pool,
        origin,
        actor,
        households,
        input.household_id,
        Target::HouseholdExport(format),
        EXPORT_PATH,
    )
    .await?;
    Ok(CallToolResult::structured(json!({
        "household_id": input.household_id,
        "format": format.as_str(),
        "download_url": url.as_str(),
        "method": "GET",
        "headers": {"Authorization": authorization},
        "expires_at": expires_at,
    })))
}

async fn issue(
    pool: &PgPool,
    origin: &Url,
    actor: &VerifiedMcpActor,
    households: &[HouseholdContext],
    household_id: Uuid,
    target: Target,
    path: &str,
) -> Result<(Url, String, chrono::DateTime<chrono::Utc>), ErrorData> {
    let is_export = matches!(target, Target::HouseholdExport(_));
    let error_for_target = |error| mcp_error(error, is_export);
    let member_id = households
        .iter()
        .find(|entry| entry.household_id == household_id)
        .map(|entry| entry.actor_id)
        .ok_or_else(|| error_for_target(Error::Denied))?;
    let url = origin
        .join(path)
        .map_err(|_| ErrorData::internal_error("Download is unavailable.", None))?;
    let token = file_credentials::issue();
    let expires_at = document_downloads::issue(
        pool,
        household_id,
        member_id,
        &actor.0,
        target,
        &file_credentials::digest(&token),
    )
    .await
    .map_err(error_for_target)?;
    Ok((url, format!("{SCHEME} {token}"), expires_at))
}

pub(crate) async fn download(
    State(state): State<ApiState>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    read(&state, &method, &headers, Endpoint::Documents).await
}

pub(crate) async fn download_export(
    State(state): State<ApiState>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    read(&state, &method, &headers, Endpoint::Exports).await
}

async fn read(
    state: &ApiState,
    method: &Method,
    headers: &HeaderMap,
    endpoint: Endpoint,
) -> Response {
    if method != Method::GET {
        return crate::with_no_store(
            (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "GET")]).into_response(),
        );
    }
    let Some(digest) = file_credentials::credential(headers, SCHEME) else {
        return crate::with_no_store(StatusCode::UNAUTHORIZED.into_response());
    };
    let (document_slot, export_slot) = match endpoint {
        Endpoint::Documents => (DOCUMENT_DOWNLOADS.try_acquire().ok(), None),
        Endpoint::Exports => (None, household_export::reserve_slot()),
    };
    if document_slot.is_none() && export_slot.is_none() {
        return crate::with_no_store(StatusCode::TOO_MANY_REQUESTS.into_response());
    }
    let _document_slot = document_slot;
    let mut response = match document_downloads::claim(&state.pool, &digest, endpoint).await {
        Ok(Download::Document(content)) => {
            serve_document_content(
                state,
                &content.object_key,
                &content.mime_type,
                &content.metadata,
            )
            .await
        }
        Ok(Download::HouseholdExport {
            format,
            household_id,
            actor_id,
        }) => {
            let format = match format {
                ExportFormat::Csv => household_export::Format::Csv,
                ExportFormat::Json => household_export::Format::Json,
            };
            let Some(slot) = export_slot else {
                return crate::with_no_store(StatusCode::INTERNAL_SERVER_ERROR.into_response());
            };
            household_export::download_snapshot_with_slot(
                state.pool.clone(),
                household_id,
                actor_id,
                format,
                slot,
            )
            .await
        }
        Err(Error::Denied) => StatusCode::UNAUTHORIZED.into_response(),
        Err(error) => {
            tracing::warn!(?error, "Download grant lookup failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    };
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

fn mcp_error(error: Error, is_export: bool) -> ErrorData {
    match error {
        Error::Denied if is_export => {
            ErrorData::invalid_params("Only the current household owner can export it.", None)
        }
        Error::Denied => ErrorData::invalid_params("Document or household not found.", None),
        Error::TooMany => ErrorData::invalid_params(
            "Use the existing download grants or wait for them to expire.",
            None,
        ),
        error => {
            tracing::warn!(?error, "Unable to prepare document download");
            ErrorData::internal_error("Document download is unavailable.", None)
        }
    }
}
