use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bookkeeping_postgres::merchant_aliases::{self, Alias, Error};
use horse_postgres_common::PgPool;
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{ApiState, SessionPrincipal, decode_household_id};

fn household_id(value: &str) -> Option<Uuid> {
    Uuid::parse_str(value)
        .ok()
        .or_else(|| decode_household_id(value))
}

pub(super) async fn list(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
) -> Response {
    let Some(household) = household_id(&household) else {
        return error(Error::Invalid);
    };
    aliases(merchant_aliases::list(&state.pool, household, actor.member_id).await)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Save {
        alias_name: String,
        display_name: String,
        expected_display_name: Option<String>,
    },
    Remove {
        alias_name: String,
        expected_display_name: String,
    },
}

pub(super) async fn change(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
    Json(action): Json<Action>,
) -> Response {
    let Some(household) = household_id(&household) else {
        return error(Error::Invalid);
    };
    aliases(apply_change(&state.pool, household, actor.member_id, action).await)
}

async fn apply_change(
    pool: &PgPool,
    household: Uuid,
    actor: Uuid,
    action: Action,
) -> Result<Vec<Alias>, Error> {
    match action {
        Action::Save {
            alias_name,
            display_name,
            expected_display_name,
        } => {
            merchant_aliases::save(
                pool,
                household,
                actor,
                &alias_name,
                &display_name,
                expected_display_name.as_deref(),
            )
            .await
        }
        Action::Remove {
            alias_name,
            expected_display_name,
        } => {
            merchant_aliases::remove(
                pool,
                household,
                actor,
                &alias_name,
                &expected_display_name,
            )
            .await
        }
    }
}

#[derive(Deserialize)]
pub(super) struct SpendingSelection {
    month: String,
    #[serde(default)]
    include_pending: bool,
}

pub(super) async fn spending(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
    Query(selection): Query<SpendingSelection>,
) -> Response {
    let Some(household) = household_id(&household) else {
        return error(Error::Invalid);
    };
    match merchant_aliases::spending(
        &state.pool,
        household,
        actor.member_id,
        &selection.month,
        selection.include_pending,
    )
    .await
    {
        Ok(rows) => json_response(spending_payload(rows)),
        Err(reason) => error(reason),
    }
}

fn aliases(result: Result<Vec<Alias>, Error>) -> Response {
    match result {
        Ok(rows) => json_response(alias_payload(rows)),
        Err(reason) => error(reason),
    }
}

fn alias_payload(rows: Vec<Alias>) -> Value {
    json!({"aliases": rows.into_iter()
        .map(|row| json!({"alias_name": row.alias_name, "display_name": row.display_name}))
        .collect::<Vec<_>>() })
}

fn spending_payload(rows: Vec<merchant_aliases::MerchantSpending>) -> Value {
    json!({"merchants": rows.into_iter()
        .map(|row| json!({"name": row.name, "amount_yen": row.amount_yen}))
        .collect::<Vec<_>>() })
}

fn json_response(payload: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(payload)).into_response()
}

fn error(reason: Error) -> Response {
    let (status, message) = match reason {
        Error::Denied => (
            StatusCode::NOT_FOUND,
            "この家計簿の店舗設定を利用できません。",
        ),
        Error::Invalid => (
            StatusCode::BAD_REQUEST,
            "異なる店舗名を200文字以内で入力してください。別表記は500件まで登録できます。",
        ),
        Error::Stale => (
            StatusCode::CONFLICT,
            "別表記の設定が変わりました。再読み込みして確認してください。",
        ),
        Error::Conflict => (
            StatusCode::CONFLICT,
            "すでに別表記として登録されている名前は、集計名に設定できません。",
        ),
        Error::Database(error) => {
            tracing::warn!(%error, "Merchant aliases persistence failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "店舗の情報を読み込めませんでした。",
            )
        }
        Error::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "店舗の情報を読み込めませんでした。",
        ),
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"message": message})),
    )
        .into_response()
}

#[derive(Clone, Copy)]
pub(super) enum McpTool {
    ListAliases,
    ManageAliases,
    Spending,
}

impl McpTool {
    pub(super) const ALL: [Self; 3] = [Self::ListAliases, Self::ManageAliases, Self::Spending];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::ListAliases => "list_merchant_aliases",
            Self::ManageAliases => "manage_merchant_aliases",
            Self::Spending => "get_merchant_spending",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let household = json!({"type":"string","format":"uuid"});
        let name = json!({"type":"string","minLength":1,"maxLength":200});
        let (description, properties, required) = match self {
            Self::ListAliases => (
                "List the household's merchant aliases and their reporting names. Available to owners, as in Horse Web.",
                json!({"household_id": household}),
                json!(["household_id"]),
            ),
            Self::ManageAliases => (
                "Save or remove a merchant alias. Show the alias, reporting name, and intended change before calling. First read list_merchant_aliases. Omit expected_display_name to add a new alias, or provide the current display_name to edit or remove it. This changes reporting, not the original names on purchases.",
                json!({
                    "household_id": household,
                    "action": {"type":"string","enum":["save","remove"]},
                    "alias_name": name,
                    "display_name": {"type":"string","minLength":1,"maxLength":200,"description":"Required for save."},
                    "expected_display_name": {"type":"string","minLength":1,"maxLength":200,"description":"Required to edit or remove an existing alias. Use the name returned by list_merchant_aliases."}
                }),
                json!(["household_id", "action", "alias_name"]),
            ),
            Self::Spending => (
                "List a Japan calendar month's spending grouped by merchant reporting name, using the same merchant aliases as Horse Web. Confirmed purchases only by default. Use a returned name with search_purchases.reporting_merchant to find the records behind a group.",
                json!({
                    "household_id": household,
                    "month": {"type":"string","pattern":"^[0-9]{4}-[0-9]{2}$"},
                    "include_pending": {"type":"boolean","default":false}
                }),
                json!(["household_id", "month"]),
            ),
        };
        let mut schema = Map::from_iter([
            ("type".to_owned(), json!("object")),
            ("properties".to_owned(), properties),
            ("required".to_owned(), required),
            ("additionalProperties".to_owned(), json!(false)),
        ]);
        let writes = matches!(self, Self::ManageAliases);
        if writes {
            schema.insert(
                "oneOf".to_owned(),
                json!([
                    {"properties": {"action": {"const":"save"}}, "required": ["display_name"]},
                    {"properties": {"action": {"const":"remove"}}, "required": ["expected_display_name"],
                     "not": {"required": ["display_name"]}}
                ]),
            );
        }
        Tool::new(self.name(), description, Arc::new(schema))
            .with_annotations(
                ToolAnnotations::new()
                    .read_only(!writes)
                    .destructive(writes)
                    .idempotent(!writes)
                    .open_world(false),
            )
            .with_meta(MetaObject(Map::from_iter([(
                "securitySchemes".to_owned(),
                json!([{"type":"oauth2","scopes":[]}]),
            )])))
    }

    pub(super) async fn execute(
        self,
        pool: &PgPool,
        arguments: Option<Map<String, Value>>,
        actor_for: impl FnOnce(Uuid) -> Option<Uuid>,
    ) -> Result<CallToolResult, ErrorData> {
        let mut arguments = arguments.unwrap_or_default();
        let household: Uuid =
            serde_json::from_value(arguments.remove("household_id").unwrap_or(Value::Null))
                .map_err(|_| invalid_arguments("Provide a valid household_id."))?;
        let actor = actor_for(household).ok_or_else(|| mcp_error(Error::Denied, self))?;
        let payload = match self {
            Self::ListAliases => {
                if !arguments.is_empty() {
                    return Err(invalid_arguments("Only household_id is accepted."));
                }
                merchant_aliases::list(pool, household, actor)
                    .await
                    .map(alias_payload)
            }
            Self::ManageAliases => {
                let action = serde_json::from_value(Value::Object(arguments)).map_err(|_| {
                    invalid_arguments("Use the fields for the selected action in the tool schema.")
                })?;
                apply_change(pool, household, actor, action)
                    .await
                    .map(alias_payload)
            }
            Self::Spending => {
                if arguments
                    .keys()
                    .any(|key| key != "month" && key != "include_pending")
                {
                    return Err(invalid_arguments(
                        "Only household_id, month, and include_pending are accepted.",
                    ));
                }
                let selection: SpendingSelection = serde_json::from_value(Value::Object(arguments))
                    .map_err(|_| invalid_arguments("Provide month as YYYY-MM."))?;
                merchant_aliases::spending(
                    pool,
                    household,
                    actor,
                    &selection.month,
                    selection.include_pending,
                )
                .await
                .map(spending_payload)
            }
        }
        .map_err(|reason| mcp_error(reason, self))?;
        Ok(CallToolResult::structured(payload))
    }
}

fn invalid_arguments(message: &'static str) -> ErrorData {
    ErrorData::invalid_params(message, Some(json!({"code": "INVALID_ARGUMENTS"})))
}

fn mcp_error(reason: Error, tool: McpTool) -> ErrorData {
    let (code, message) = match reason {
        Error::Denied if matches!(tool, McpTool::Spending) => (
            "HOUSEHOLD_UNAVAILABLE",
            "You cannot read spending in this household.",
        ),
        Error::Denied => (
            "HOUSEHOLD_UNAVAILABLE",
            "You must be an owner of this household to manage merchant aliases.",
        ),
        Error::Invalid if matches!(tool, McpTool::Spending) => {
            ("INVALID_MONTH", "Use a valid month in YYYY-MM format.")
        }
        Error::Invalid => (
            "INVALID_ALIAS",
            "Use two different merchant names, at most 200 characters each. A household can have up to 500 aliases.",
        ),
        Error::Stale => (
            "STALE_ALIAS",
            "This alias has changed. Call list_merchant_aliases and check its current display_name before retrying.",
        ),
        Error::Conflict => (
            "ALIAS_CONFLICT",
            "A merchant name cannot serve as both an alias and a reporting name.",
        ),
        Error::Database(error) => {
            tracing::warn!(%error, "MCP merchant aliases persistence failed");
            return ErrorData::internal_error("Merchant information is unavailable.", None);
        }
        Error::Unavailable => {
            return ErrorData::internal_error("Merchant information is unavailable.", None);
        }
    };
    ErrorData::invalid_params(message, Some(json!({"code": code})))
}
