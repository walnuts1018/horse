use std::sync::Arc;

use evidence_postgres::document_memos::{
    self, Actor, Error, MAX_MEMOS, PurchaseMemoCursor, Update,
};
use horse_graphql_api::node_id::{self, NodeKind};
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

fn memo_list(memos: std::collections::BTreeMap<Uuid, document_memos::Memo>) -> Vec<Value> {
    memos
        .into_iter()
        .map(|(id, memo)| json!({"document_id": id, "memo": memo.json()}))
        .collect()
}

pub(super) fn contains(name: &str) -> bool {
    [GET, UPDATE].contains(&name)
}

pub(super) fn tools() -> impl Iterator<Item = Tool> {
    [GET, UPDATE].into_iter().map(|name| {
        let uuid = json!({"type":"string", "format":"uuid"});
        let (description, key, items) = if name == GET {
            (
                "Read the latest text and personal-statement evidence memos. Supply document_ids or purchase_ids, not both. Purchase IDs from create_purchase or search_purchases are accepted (UUID or Relay ID). The purchases list maps accessible purchases to memo document IDs. Use those document IDs and memo revisions with update_evidence_memos. Supply up to 25 purchase IDs and pass next_cursor back with the same household_id and purchase_ids to continue. A purchase may appear on multiple pages. Purchases without memos have an empty document_ids list.",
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
        let mut properties = Map::from_iter([
            ("household_id".to_owned(), uuid),
            (key.to_owned(), json!({"type":"array","minItems":1,"maxItems":MAX_MEMOS,"items":items})),
        ]);
        if name == GET {
            properties.insert(
                "purchase_ids".into(),
                json!({"type":"array","minItems":1,"maxItems":MAX_MEMOS,"items":{"type":"string","maxLength":128}}),
            );
            properties.insert(
                "cursor".into(),
                json!({
                    "type":"object","additionalProperties":false,"required":["purchase_id"],
                    "properties":{
                        "purchase_id":{"type":"string","maxLength":128},
                        "document_id":{"type":["string","null"],"format":"uuid"}
                    },
                    "description":"Use the previous response's next_cursor unchanged with the same purchase_ids."
                }),
            );
        }
        let mut schema = Map::from_iter([
            ("type".to_owned(), json!("object")),
            ("additionalProperties".to_owned(), json!(false)),
            ("required".to_owned(), if name == GET { json!(["household_id"]) } else { json!(["household_id", key]) }),
            ("properties".to_owned(), Value::Object(properties)),
        ]);
        if name == GET {
            schema.insert(
                "oneOf".into(),
                json!([{"required":["document_ids"]},{"required":["purchase_ids"]}]),
            );
        }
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
    document_ids: Option<Vec<Uuid>>,
    purchase_ids: Option<Vec<String>>,
    cursor: Option<MemoLookupCursor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoLookupCursor {
    purchase_id: String,
    document_id: Option<Uuid>,
}

fn purchase_uuid(id: &str) -> Result<Uuid, ErrorData> {
    if id.len() > 128 {
        return Err(error(Error::Invalid));
    }
    node_id::decode(id, NodeKind::Purchase)
        .or_else(|_| Uuid::parse_str(id))
        .map_err(|_| error(Error::Invalid))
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
            let member_id = member(form.household_id)?;
            match (form.document_ids, form.purchase_ids, form.cursor) {
                (Some(document_ids), None, None) => {
                    document_memos::lookup(pool, form.household_id, member_id, &document_ids).await
                }
                (None, Some(purchase_ids), cursor) => {
                    let ids = purchase_ids
                        .iter()
                        .map(|id| purchase_uuid(id))
                        .collect::<Result<Vec<_>, _>>()?;
                    let cursor = cursor
                        .map(|cursor| {
                            purchase_uuid(&cursor.purchase_id).map(|purchase_id| PurchaseMemoCursor {
                                purchase_id,
                                document_id: cursor.document_id,
                            })
                        })
                        .transpose()?;
                    let result = document_memos::lookup_purchases(
                        pool,
                        form.household_id,
                        member_id,
                        &ids,
                        cursor,
                    )
                    .await
                    .map_err(error)?;
                    let purchases = result
                        .purchases
                        .into_iter()
                        .map(|(id, document_ids)| {
                            json!({
                                "purchase_id": node_id::encode(NodeKind::Purchase, id).0,
                                "document_ids": document_ids,
                            })
                        })
                        .collect::<Vec<_>>();
                    return Ok(CallToolResult::structured(json!({
                        "memos": memo_list(result.memos),
                        "purchases": purchases,
                        "next_cursor": result.next_cursor.map(|cursor| json!({
                            "purchase_id": node_id::encode(NodeKind::Purchase, cursor.purchase_id).0,
                            "document_id": cursor.document_id,
                        })),
                    })));
                }
                _ => return Err(error(Error::Invalid)),
            }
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
        "memos": memo_list(memos),
    })))
}

fn error(error: Error) -> ErrorData {
    match error {
        Error::Invalid => ErrorData::invalid_params(
            "Provide either document_ids or purchase_ids once for reads. Split large batches. For updates, check document IDs, current revisions and nonempty memo lengths.",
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
