use std::sync::Arc;

use evidence_postgres::document_memos::{self, Actor, Error, MAX_MEMOS, Update};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor};

const GET: &str = "get_evidence_memos";
const UPDATE: &str = "update_evidence_memos";

pub(super) fn contains(name: &str) -> bool {
    [GET, UPDATE].contains(&name)
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    [GET, UPDATE].into_iter().map(|name| {
        let uuid = json!({"type":"string", "format":"uuid"});
        let (description, key, items) = if name == GET {
            (
                "Read the latest editable-text and personal-statement evidence memos by document ID. Returns the text, revision and editability. Uploaded files, URLs and external references have no memo.",
                "document_ids",
                uuid.clone(),
            )
        } else {
            (
                "Update one or more evidence memos, up to 25 in one household. Show the new text to the user first. Read the current revision first. A stale revision rejects the entire batch. The original evidence and any attachment are not changed.",
                "updates",
                json!({
                    "type":"object", "additionalProperties":false,
                    "required":["document_id","expected_revision","text"],
                    "properties":{
                        "document_id":uuid.clone(),
                        "expected_revision":{"type":"integer","minimum":1,"maximum":i32::MAX},
                        "text":{"type":"string","minLength":1,"maxLength":16000}
                    }
                }),
            )
        };
        let properties = Map::from_iter([
            ("household_id".to_owned(), uuid),
            (key.to_owned(), json!({"type":"array","minItems":1,"maxItems":MAX_MEMOS,"items":items})),
        ]);
        let schema = Map::from_iter([
            ("type".to_owned(), json!("object")),
            ("additionalProperties".to_owned(), json!(false)),
            ("required".to_owned(), json!(["household_id", key])),
            ("properties".to_owned(), Value::Object(properties)),
        ]);
        Tool::new(name, description, Arc::new(schema)).with_annotations(
            ToolAnnotations::new().read_only(name == GET).destructive(false).idempotent(true).open_world(false),
        )
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(), json!([{"type":"oauth2", "scopes":[]}]),
        )])))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetInput {
    household_id: Uuid,
    document_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateInput {
    household_id: Uuid,
    updates: Vec<UpdateMemo>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateMemo {
    document_id: Uuid,
    expected_revision: i32,
    text: String,
}

pub(super) async fn execute(
    pool: &PgPool,
    actor: &VerifiedMcpActor,
    households: &[HouseholdContext],
    name: &str,
    args: Option<Map<String, Value>>,
) -> Result<CallToolResult, ErrorData> {
    let input = Value::Object(args.unwrap_or_default());
    let member = |household_id| {
        households
            .iter()
            .find(|household| household.household_id == household_id)
            .map(|household| household.actor_id)
            .ok_or_else(|| error(Error::NotFound))
    };
    let memos = match name {
        GET => {
            let form: GetInput =
                serde_json::from_value(input).map_err(|_| error(Error::Invalid))?;
            document_memos::lookup(
                pool,
                form.household_id,
                member(form.household_id)?,
                &form.document_ids,
            )
            .await
        }
        UPDATE => {
            let form: UpdateInput =
                serde_json::from_value(input).map_err(|_| error(Error::Invalid))?;
            document_memos::update(
                pool,
                Some(form.household_id),
                Actor {
                    member_id: member(form.household_id)?,
                    subject: &actor.0,
                },
                form.updates
                    .into_iter()
                    .map(|memo| Update {
                        document_id: memo.document_id,
                        expected_revision: memo.expected_revision,
                        text: memo.text,
                    })
                    .collect(),
            )
            .await
        }
        _ => return Err(error(Error::Invalid)),
    }
    .map_err(error)?;
    Ok(CallToolResult::structured(json!({
        "memos": memos.into_iter().map(|(id, memo)| json!({"document_id": id, "memo": memo.json()})).collect::<Vec<_>>(),
    })))
}

fn error(error: Error) -> ErrorData {
    match error {
        Error::Invalid => ErrorData::invalid_params(
            "Check the document IDs, current revisions and nonempty memo lengths; supply each ID once.",
            Some(json!({"code":"INVALID_INPUT"})),
        ),
        Error::NotFound => ErrorData::invalid_params(
            "The evidence memo is not available for this user or household.",
            Some(json!({"code":"EVIDENCE_MEMO_UNAVAILABLE"})),
        ),
        Error::Conflict => ErrorData::invalid_params(
            "A memo changed after it was read. No memos were updated. Reload the current revisions before trying again.",
            Some(json!({"code":"REVISION_CONFLICT"})),
        ),
        Error::Database(error) => {
            tracing::warn!(%error, "Evidence memo operation failed");
            ErrorData::internal_error("Evidence memos could not be loaded or updated.", None)
        }
        Error::Unavailable => ErrorData::internal_error("The database is unavailable.", None),
    }
}

#[cfg(test)]
#[path = "mcp_evidence_memos_db_test.rs"]
mod tests;
