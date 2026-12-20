use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use evidence_postgres::{
    document_memos::{self, Actor},
    document_metadata::{self, Error as MetadataError, Update},
};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor};
use crate::{
    ApiState, DOCUMENT_SOURCE_KINDS, SessionPrincipal,
    document_reads::{self, ListFilter, PAGE_DEFAULT, PAGE_MAX, ReadError},
};

#[derive(Clone, Copy)]
pub(super) enum DocumentTool {
    List,
    Get,
}

impl DocumentTool {
    pub(super) const ALL: [Self; 2] = [Self::List, Self::Get];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::List => "list_documents",
            Self::Get => "get_document",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let household_id = json!({"type": "string", "format": "uuid"});
        let (description, required, properties) = match self {
            Self::List => (
                "List evidence documents in a household by filename, source kind, registration dates (Japan time), and confirmation. Supply next_cursor as after to continue with the same filters.",
                json!(["household_id"]),
                json!({
                    "household_id": household_id,
                    "first": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "default": PAGE_DEFAULT},
                    "after": {"type": "string"},
                    "file_name": {"type": "string", "description": "Case-insensitive substring of the original filename."},
                    "source_kind": {"type": "string", "enum": DOCUMENT_SOURCE_KINDS},
                    "from": {"type": "string", "format": "date", "description": "Inclusive registration date in Japan time."},
                    "to": {"type": "string", "format": "date", "description": "Inclusive registration date in Japan time."},
                    "confirmed": {"type": "boolean"},
                }),
            ),
            Self::Get => (
                "Read the metadata of one evidence document, including links and attachments. This tool does not return the file contents. Use the document_id from list_documents or a successful upload.",
                json!(["household_id", "document_id"]),
                json!({
                    "household_id": household_id,
                    "document_id": {"type": "string", "format": "uuid"},
                }),
            ),
        };
        Tool::new(
            self.name(),
            description,
            Arc::new(Map::from_iter([
                ("type".into(), json!("object")),
                ("required".into(), required),
                ("additionalProperties".into(), json!(false)),
                ("properties".into(), properties),
            ])),
        )
        .with_annotations(ToolAnnotations::new().read_only(true).open_world(false))
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(),
            json!([{"type": "oauth2", "scopes": []}]),
        )])))
    }

    pub(super) async fn call(
        self,
        pool: &PgPool,
        households: &[HouseholdContext],
        args: Option<Map<String, Value>>,
    ) -> Result<CallToolResult, ErrorData> {
        let args = Value::Object(args.unwrap_or_default());
        let actor = |household_id| {
            households
                .iter()
                .find(|household| household.household_id == household_id)
                .map(|household| household.actor_id)
                .ok_or_else(|| mcp_error(ReadError::HouseholdNotFound))
        };
        let result = match self {
            Self::List => {
                let input: ListInput =
                    serde_json::from_value(args).map_err(|_| invalid_input("list_documents"))?;
                let page = document_reads::list(
                    pool,
                    actor(input.household_id)?,
                    input.household_id,
                    ListFilter {
                        first: input.first.unwrap_or(PAGE_DEFAULT),
                        after: input.after.as_deref(),
                        source_kind: input.source_kind.as_deref(),
                        from: input.from.as_deref(),
                        to: input.to.as_deref(),
                        confirmed: input.confirmed,
                        file_name: input.file_name.as_deref().unwrap_or_default(),
                    },
                )
                .await
                .map_err(mcp_error)?;
                json!(page)
            }
            Self::Get => {
                let input: GetInput =
                    serde_json::from_value(args).map_err(|_| invalid_input("get_document"))?;
                let document = document_reads::one(
                    pool,
                    actor(input.household_id)?,
                    input.document_id,
                    Some(input.household_id),
                )
                .await
                .map_err(mcp_error)?;
                json!(document)
            }
        };
        Ok(CallToolResult::structured(result))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListInput {
    household_id: Uuid,
    first: Option<i64>,
    after: Option<String>,
    source_kind: Option<String>,
    from: Option<String>,
    to: Option<String>,
    confirmed: Option<bool>,
    file_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetInput {
    household_id: Uuid,
    document_id: Uuid,
}

fn invalid_input(tool: &str) -> ErrorData {
    ErrorData::invalid_params(format!("Provide valid arguments for {tool}."), None)
}

fn mcp_error(error: ReadError) -> ErrorData {
    match error {
        ReadError::Invalid(message) => ErrorData::invalid_params(message, None),
        ReadError::HouseholdNotFound | ReadError::DocumentNotFound => {
            ErrorData::invalid_params("Document or household not found.", None)
        }
        ReadError::Unavailable => {
            ErrorData::internal_error("Document retrieval is unavailable.", None)
        }
    }
}

pub(super) const UPDATE_METADATA: &str = "update_document_metadata";

pub(super) fn update_metadata_tool() -> Tool {
    let schema = json!({
        "type":"object","additionalProperties":false,
        "required":["household_id","document_id","expected_revision"],
        "anyOf":[{"required":["title"]},{"required":["source_kind"]}],
        "properties":{
            "household_id":{"type":"string","format":"uuid"},
            "document_id":{"type":"string","format":"uuid"},
            "expected_revision":{"type":"integer","minimum":1,"description":"metadata_revision from get_document."},
            "title":{"type":"string","maxLength":document_metadata::TITLE_MAX_CHARS,"description":"Display title. Use an empty string to restore the original filename."},
            "source_kind":{"type":"string","enum":DOCUMENT_SOURCE_KINDS,"description":"Correct the kind of an unused uploaded file. Imported or reconciled records keep their original kind."}
        }
    });
    Tool::new(
        UPDATE_METADATA,
        "Edit a document's display title or correct the source kind of an unused upload. Get the current metadata_revision with get_document. This does not change the original filename, bytes, document ownership or existing links.",
        Arc::new(schema.as_object().expect("object schema").clone()),
    )
    .with_annotations(
        ToolAnnotations::new().read_only(false).destructive(false).open_world(false),
    )
    .with_meta(MetaObject(Map::from_iter([(
        "securitySchemes".into(),
        json!([{"type":"oauth2","scopes":[]}]),
    )])))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MetadataPatch {
    expected_revision: i32,
    title: Option<String>,
    source_kind: Option<String>,
}

impl MetadataPatch {
    fn update(self, document_id: Uuid) -> Update {
        Update {
            document_id,
            expected_revision: self.expected_revision,
            title: self.title,
            source_kind: self.source_kind,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MetadataArgs {
    household_id: Uuid,
    document_id: Uuid,
    expected_revision: i32,
    title: Option<String>,
    source_kind: Option<String>,
}

pub(super) async fn update_mcp(
    pool: &PgPool,
    caller: &VerifiedMcpActor,
    households: &[HouseholdContext],
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let args: MetadataArgs = serde_json::from_value(Value::Object(args.unwrap_or_default()))
        .map_err(|_| invalid_input(UPDATE_METADATA))?;
    let household = households
        .iter()
        .find(|entry| entry.household_id == args.household_id)
        .ok_or_else(|| mcp_error(ReadError::HouseholdNotFound))?;
    let updated = document_metadata::update(
        pool,
        Some(args.household_id),
        Actor {
            member_id: household.actor_id,
            subject: &caller.0,
        },
        Update {
            document_id: args.document_id,
            expected_revision: args.expected_revision,
            title: args.title,
            source_kind: args.source_kind,
        },
    )
    .await
    .map_err(metadata_error)?;
    let mut output = updated.json();
    output["document_id"] = json!(args.document_id);
    Ok(CallToolResult::structured(output))
}

pub(crate) async fn update_web(
    State(state): State<ApiState>,
    Path(document_id): Path<Uuid>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(patch): Json<MetadataPatch>,
) -> Response {
    let result = document_metadata::update(
        &state.pool,
        None,
        Actor {
            member_id: principal.member_id,
            subject: &principal.subject,
        },
        patch.update(document_id),
    )
    .await;
    match result {
        Ok(value) => ([(header::CACHE_CONTROL, "no-store")], Json(value.json())).into_response(),
        Err(error) => {
            let (status, code, _, message) = metadata_failure(error);
            (
                status,
                [(header::CACHE_CONTROL, "no-store")],
                Json(json!({
                    "code": code, "message": message,
                })),
            )
                .into_response()
        }
    }
}

pub(super) fn metadata_error(error: MetadataError) -> ErrorData {
    let (status, code, message, _) = metadata_failure(error);
    let details = Some(json!({"code":code}));
    if status.is_server_error() {
        ErrorData::internal_error(message, details)
    } else {
        ErrorData::invalid_params(message, details)
    }
}

fn metadata_failure(
    error: MetadataError,
) -> (StatusCode, &'static str, &'static str, &'static str) {
    match error {
        MetadataError::Access(document_memos::Error::NotFound) => (
            StatusCode::NOT_FOUND,
            "DOCUMENT_UNAVAILABLE",
            "The document is unavailable in this household.",
            "この家計簿で添付を確認できません。",
        ),
        MetadataError::Invalid => (
            StatusCode::BAD_REQUEST,
            "INVALID_DOCUMENT_METADATA",
            "Enter a valid title or supported source kind.",
            "表示名または資料の種類を確認してください。",
        ),
        MetadataError::Conflict => (
            StatusCode::CONFLICT,
            "STALE_DOCUMENT_METADATA",
            "Document details changed. Read get_document before retrying.",
            "添付の詳細が変更されました。開き直して確認してください。",
        ),
        MetadataError::VersionRequired => (
            StatusCode::CONFLICT,
            "DOCUMENT_METADATA_VERSION_REQUIRED",
            "This document was already classified, named, or used. Read get_document and use update_document_metadata with its current metadata_revision.",
            "添付の詳細を開き直し、現在の版から編集してください。",
        ),
        MetadataError::SourceInUse => (
            StatusCode::CONFLICT,
            "DOCUMENT_SOURCE_KIND_LOCKED",
            "Only unused uploads can be reclassified. Keep this source for its history and register a separate document with the correct kind if needed.",
            "使用済みの添付やテキスト資料の種類は変更できません。必要なら正しい種類で別の資料を登録してください。",
        ),
        MetadataError::Access(_) | MetadataError::Database(_) | MetadataError::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "DOCUMENT_METADATA_UNAVAILABLE",
            "Document details could not be saved.",
            "添付の詳細を保存できませんでした。",
        ),
    }
}
