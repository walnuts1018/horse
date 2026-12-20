use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use cross_context_postgres::{
    personal_transfer_revisions as personal, shared_deposit_revisions as deposits,
};
use horse_graphql_api::node_id::decode_member_id;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiState, SessionPrincipal, decode_household_id};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    SharedDeposit,
    Gift,
    SettlementTransfer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    kind: Kind,
    from_member_id: String,
    to_member_id: Option<String>,
    amount_yen: i64,
    occurred_at: DateTime<Utc>,
    description: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Update,
    Cancel,
}

enum RevisionFailure {
    Transfer(deposits::Error),
    Matched,
    InvalidJournal,
}

impl From<deposits::Error> for RevisionFailure {
    fn from(error: deposits::Error) -> Self {
        Self::Transfer(error)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    household_id: String,
    shared_deposit: bool,
    action: Action,
    expected_revision: i64,
    reason: String,
    idempotency_key: String,
    replacement: Option<Replacement>,
}

pub(super) async fn apply(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Path(record): Path<Uuid>,
    Json(input): Json<Input>,
) -> Response {
    let Some(household_id) = decode_household_id(&input.household_id) else {
        return failure(deposits::Error::InvalidInput);
    };
    let Input {
        shared_deposit,
        action,
        expected_revision,
        reason,
        idempotency_key,
        replacement,
        ..
    } = input;
    if matches!(action, Action::Update) != replacement.is_some() {
        return failure(deposits::Error::InvalidInput);
    }
    let actor_id = principal.member_id;
    let revisions = async {
        if shared_deposit {
            let change = match replacement {
                Some(update) => {
                    if !matches!(update.kind, Kind::SharedDeposit) || update.to_member_id.is_some()
                    {
                        return Err(deposits::Error::InvalidInput.into());
                    }
                    deposits::Change::Update(deposits::Replacement {
                        member_id: member(&update.from_member_id)?,
                        amount_yen: update.amount_yen,
                        occurred_at: update.occurred_at,
                        description: Some(update.description),
                    })
                }
                None => deposits::Change::Cancel,
            };
            let result = deposits::revise(
                &state.pool,
                deposits::Revise {
                    household_id,
                    actor_id,
                    deposit_id: record,
                    expected_revision,
                    reason,
                    idempotency_key,
                    change,
                },
            )
            .await?;
            Ok(result.deposit.revision)
        } else {
            let change = match replacement {
                Some(update) => personal::Change::Update(personal::Replacement {
                    kind: match update.kind {
                        Kind::Gift => personal::Kind::Gift,
                        Kind::SettlementTransfer => personal::Kind::Settlement,
                        Kind::SharedDeposit => return Err(deposits::Error::InvalidInput.into()),
                    },
                    from_member_id: member(&update.from_member_id)?,
                    to_member_id: update
                        .to_member_id
                        .as_deref()
                        .ok_or(deposits::Error::InvalidInput)
                        .and_then(member)?,
                    amount_yen: update.amount_yen,
                    occurred_at: update.occurred_at,
                    description: update.description,
                }),
                None => personal::Change::Cancel,
            };
            let result = personal::revise(
                &state.pool,
                personal::Revise {
                    household_id,
                    actor_id,
                    original_kind: None,
                    transfer_id: record,
                    expected_revision,
                    reason,
                    idempotency_key,
                    change,
                },
            )
            .await
            .map_err(|error| match error {
                personal::Error::Matched => RevisionFailure::Matched,
                personal::Error::InvalidJournal => RevisionFailure::InvalidJournal,
                personal::Error::InvalidInput => deposits::Error::InvalidInput.into(),
                personal::Error::NotFound => deposits::Error::NotFound.into(),
                personal::Error::Conflict | personal::Error::Unsupported => {
                    deposits::Error::Conflict.into()
                }
                personal::Error::ClosedPeriod => deposits::Error::ClosedPeriod.into(),
                personal::Error::Database(error) => deposits::Error::Database(error).into(),
                personal::Error::Pool(error) => deposits::Error::Pool(error).into(),
            })?;
            Ok(result.transfer.revision)
        }
    }
    .await;
    match revisions {
        Ok(revision) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"revision": revision})),
        )
            .into_response(),
        Err(RevisionFailure::Transfer(error)) => failure(error),
        Err(RevisionFailure::Matched) => revision_error(
            StatusCode::CONFLICT,
            "確認画面で対応する明細を未照合に戻してから、返済を取り消してください。",
        ),
        Err(RevisionFailure::InvalidJournal) => revision_error(
            StatusCode::CONFLICT,
            "元の口座仕訳を確認できないため、返済を取り消せません。",
        ),
    }
}

fn member(raw: &str) -> Result<Uuid, deposits::Error> {
    decode_member_id(raw).ok_or(deposits::Error::InvalidInput)
}

fn failure(error: deposits::Error) -> Response {
    let (status, message) = match error {
        deposits::Error::InvalidInput => (StatusCode::BAD_REQUEST, "入力内容を確認してください。"),
        deposits::Error::NotFound => (StatusCode::NOT_FOUND, "入出金の記録が見つかりません。"),
        deposits::Error::Conflict => (
            StatusCode::CONFLICT,
            "記録が更新されたか、変更できません。履歴を再取得してください。",
        ),
        deposits::Error::ClosedPeriod => (
            StatusCode::CONFLICT,
            "確定済みの過去の精算期間に含まれるため変更できません。",
        ),
        error => {
            tracing::warn!(?error, "Could not revise a settlement transfer");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "変更を保存できませんでした。",
            )
        }
    };
    revision_error(status, message)
}

fn revision_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"error": message})),
    )
        .into_response()
}
