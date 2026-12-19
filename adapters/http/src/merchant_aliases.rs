use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bookkeeping_postgres::merchant_aliases::{self, Alias, Error};
use serde::Deserialize;
use serde_json::{Value, json};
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
    let result = match action {
        Action::Save {
            alias_name,
            display_name,
            expected_display_name,
        } => {
            merchant_aliases::save(
                &state.pool,
                household,
                actor.member_id,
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
                &state.pool,
                household,
                actor.member_id,
                &alias_name,
                &expected_display_name,
            )
            .await
        }
    };
    aliases(result)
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
        Ok(rows) => json_response(json!({"merchants": rows.into_iter()
            .map(|row| json!({"name": row.name, "amount_yen": row.amount_yen}))
            .collect::<Vec<_>>() })),
        Err(reason) => error(reason),
    }
}

fn aliases(result: Result<Vec<Alias>, Error>) -> Response {
    match result {
        Ok(rows) => json_response(json!({"aliases":rows.into_iter()
            .map(|row| json!({"alias_name": row.alias_name, "display_name": row.display_name}))
            .collect::<Vec<_>>() })),
        Err(reason) => error(reason),
    }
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
