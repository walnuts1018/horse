use std::sync::Arc;

use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::HouseholdContext;
use crate::{
    DOCUMENT_SOURCE_KINDS,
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
