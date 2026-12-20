use std::sync::Arc;

use evidence_postgres::document_deletions::{self, Actor, Approval, Blocked, DocumentRef, Error};
use horse_object_storage::ObjectStore;
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor, file_credentials};

pub(super) const PREVIEW: &str = "preview_document_deletion";
pub(super) const DELETE: &str = "delete_document";

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    [false, true].into_iter().map(|destructive| {
        let mut properties = Map::from_iter([
            ("household_id".into(), json!({"type":"string","format":"uuid"})),
            ("document_id".into(), json!({"type":"string","format":"uuid"})),
        ]);
        let mut required = vec!["household_id", "document_id"];
        let (name, description) = if destructive {
            properties.insert("preview_id".into(), json!({"type":"string","format":"uuid"}));
            properties.insert("summary".into(), json!({"type":"string","minLength":1}));
            required.extend(["preview_id", "summary"]);
            (
                DELETE,
                "Remove one saved evidence document that is not linked to a record. The preview lists the statement lines, statement history and memo records it will remove. Require explicit human approval in the MCP client and pass the preview's execution_arguments unchanged. Do not execute when approval was rejected or not shown.",
            )
        } else {
            (
                PREVIEW,
                "Preview removal of one saved, unlinked evidence document, including its statement lines, statement history and memo records. Documents linked to a record, with confirmation history, or with parent/child attachments cannot be removed.",
            )
        };
        Tool::new(
            name,
            description,
            Arc::new(Map::from_iter([
                ("type".into(), json!("object")),
                ("required".into(), json!(required)),
                ("additionalProperties".into(), json!(false)),
                ("properties".into(), json!(properties)),
            ])),
        )
        .with_annotations(
            ToolAnnotations::new()
                .read_only(!destructive)
                .destructive(destructive)
                .idempotent(false)
                .open_world(false),
        )
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(),
            json!([{"type":"oauth2","scopes":[]}]),
        )])))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewInput {
    household_id: Uuid,
    document_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteInput {
    household_id: Uuid,
    document_id: Uuid,
    preview_id: Uuid,
    summary: String,
}

pub(super) async fn execute(
    pool: &PgPool,
    store: Option<&ObjectStore>,
    actor: &VerifiedMcpActor,
    households: &[HouseholdContext],
    name: &str,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let store =
        store.ok_or_else(|| ErrorData::internal_error("Document storage unavailable.", None))?;
    let args = Value::Object(args.unwrap_or_default());
    let actor_for = |household_id| -> Result<Actor<'_>, ErrorData> {
        let member = households
            .iter()
            .find(|entry| entry.household_id == household_id)
            .ok_or_else(|| tool_error(Error::NotFound))?;
        Ok(Actor {
            member_id: member.actor_id,
            subject: &actor.0,
        })
    };
    let result = match name {
        PREVIEW => {
            let input: PreviewInput = serde_json::from_value(args).map_err(|_| {
                ErrorData::invalid_params("Provide household_id and document_id.", None)
            })?;
            let preview_id = Uuid::new_v4();
            let preview = document_deletions::preview(
                pool,
                actor_for(input.household_id)?,
                DocumentRef {
                    household_id: Some(input.household_id),
                    document_id: input.document_id,
                },
                &file_credentials::digest(&preview_id.simple().to_string()),
            )
            .await
            .map_err(tool_error)?;
            json!({
                "expires_at": preview.expires_at,
                "household_name": preview.household_name,
                "display_name": preview.display_name,
                "filename": preview.filename,
                "source_kind": preview.source_kind,
                "mime_type": preview.mime_type,
                "observation_count": preview.observation_count,
                "observation_history_count": preview.observation_history_count,
                "has_memo": preview.has_memo,
                "memo_revision_count": preview.memo_revision_count,
                "execution_arguments": {
                    "household_id": input.household_id,
                    "document_id": input.document_id,
                    "preview_id": preview_id,
                    "summary": preview.summary,
                }
            })
        }
        DELETE => {
            let input: DeleteInput = serde_json::from_value(args).map_err(|_| {
                ErrorData::invalid_params(
                    "Pass execution_arguments from a fresh deletion preview.",
                    None,
                )
            })?;
            let preview_digest = file_credentials::digest(&input.preview_id.simple().to_string());
            let deleted = document_deletions::delete_approved(
                pool,
                actor_for(input.household_id)?,
                input.household_id,
                input.document_id,
                Approval {
                    preview_digest: &preview_digest,
                    summary: &input.summary,
                },
            )
            .await
            .map_err(tool_error)?;
            crate::delete_document_objects(pool, store, deleted).await;
            json!({"document_id": input.document_id, "deleted": true})
        }
        _ => return Err(ErrorData::invalid_params("Unknown tool.", None)),
    };
    Ok(CallToolResult::structured(result))
}

fn tool_error(error: Error) -> ErrorData {
    let invalid = |message, code| ErrorData::invalid_params(message, Some(json!({"code": code})));
    match error {
        Error::Blocked(Blocked::Evidence) => invalid(
            "This document is linked to a record. Remove the association before deleting the document.",
            "EVIDENCE_LINKED",
        ),
        Error::Blocked(Blocked::ConfirmationHistory) => invalid(
            "This document has confirmation history and cannot be deleted.",
            "CONFIRMATION_HISTORY",
        ),
        Error::Blocked(Blocked::Attachment) => invalid(
            "This document is a parent or child attachment and cannot be deleted separately.",
            "DOCUMENT_ATTACHMENT",
        ),
        Error::NotFound => invalid("The document or household does not exist.", "NOT_FOUND"),
        Error::StalePreview => invalid(
            "The preview expired or the document, requested summary or approval changed. Request a new preview.",
            "STALE_PREVIEW",
        ),
        Error::TooManyPreviews => invalid(
            "Wait for the existing deletion previews to expire.",
            "TOO_MANY_PREVIEWS",
        ),
        error => {
            tracing::error!(?error, "Document deletion failed");
            ErrorData::internal_error("Document deletion is unavailable.", None)
        }
    }
}

#[cfg(test)]
#[path = "mcp_document_deletions_db_test.rs"]
mod tests;
