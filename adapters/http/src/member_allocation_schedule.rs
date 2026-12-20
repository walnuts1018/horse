use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use horse_postgres_common::PgPool;
use household_postgres::member_allocation::{
    MemberAllocationError, MemberAllocationIssue, MemberAllocationWeight, ScheduleChange,
    ScheduledRevision, modify_schedule, scheduled_revisions,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ApiState, SessionPrincipal, decode_household_id, decode_relay_uuid};

pub(super) async fn list(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
) -> Response {
    let Some(household) = decode_household_id(&household) else {
        return error(MemberAllocationError::NotFound);
    };
    match scheduled_revisions(&state.pool, actor.member_id, household).await {
        Ok(rows) => (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(revisions_json(rows)),
        )
            .into_response(),
        Err(reason) => error(reason),
    }
}

pub(super) fn revisions_json(rows: Vec<ScheduledRevision>) -> Value {
    json!(
        rows.into_iter()
            .map(|row| {
                json!({
                    "effective_from": row.effective_from,
                    "version": row.version.to_string(),
                })
            })
            .collect::<Vec<_>>()
    )
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Create {
        effective_from: String,
        allocations: Vec<Weight>,
    },
    Revise {
        original_date: String,
        expected_version: String,
        effective_from: String,
        allocations: Vec<Weight>,
    },
    Cancel {
        original_date: String,
        expected_version: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Weight {
    member_id: String,
    weight: i32,
}

fn date(value: &str) -> Result<NaiveDate, MemberAllocationError> {
    value
        .parse()
        .map_err(|_| MemberAllocationIssue::InvalidWeight.into())
}

fn original(date_value: &str, revision: &str) -> Result<ScheduledRevision, MemberAllocationError> {
    Ok(ScheduledRevision {
        effective_from: date(date_value)?,
        version: revision
            .parse::<i64>()
            .ok()
            .filter(|&v| v > 0)
            .ok_or(MemberAllocationError::Conflict)?,
    })
}

fn weights(values: Vec<Weight>) -> Result<Vec<MemberAllocationWeight>, MemberAllocationError> {
    values
        .into_iter()
        .map(|value| {
            Ok(MemberAllocationWeight {
                member_id: Uuid::parse_str(&value.member_id)
                    .ok()
                    .or_else(|| decode_relay_uuid(&value.member_id, "Member"))
                    .ok_or(MemberAllocationIssue::InvalidMember)?,
                weight: value.weight,
            })
        })
        .collect()
}

pub(super) async fn change(
    State(state): State<ApiState>,
    SessionPrincipal(actor): SessionPrincipal,
    Path(household): Path<String>,
    Json(action): Json<Action>,
) -> Response {
    let Some(household) = decode_household_id(&household) else {
        return error(MemberAllocationError::NotFound);
    };
    let result = apply_change(&state.pool, actor.member_id, household, action).await;
    match result {
        Ok(()) => (
            [(header::CACHE_CONTROL, "private, no-store")],
            StatusCode::NO_CONTENT,
        )
            .into_response(),
        Err(reason) => error(reason),
    }
}

pub(super) async fn apply_change(
    pool: &PgPool,
    actor: Uuid,
    household: Uuid,
    action: Action,
) -> Result<(), MemberAllocationError> {
    let allocations;
    let change = match action {
        Action::Create {
            effective_from,
            allocations: input,
        } => {
            allocations = weights(input)?;
            ScheduleChange::Create {
                date: date(&effective_from)?,
                weights: &allocations,
            }
        }
        Action::Revise {
            original_date,
            expected_version,
            effective_from,
            allocations: input,
        } => {
            allocations = weights(input)?;
            ScheduleChange::Revise {
                original: original(&original_date, &expected_version)?,
                replacement: Some((date(&effective_from)?, &allocations)),
            }
        }
        Action::Cancel {
            original_date,
            expected_version,
        } => ScheduleChange::Revise {
            original: original(&original_date, &expected_version)?,
            replacement: None,
        },
    };
    modify_schedule(pool, actor, household, change).await
}

fn error(reason: MemberAllocationError) -> Response {
    let (status, message) = match reason {
        MemberAllocationError::Invalid(_) => (
            StatusCode::BAD_REQUEST,
            "適用開始日とメンバーの負担割合を確認してください。",
        ),
        MemberAllocationError::NotFound => (
            StatusCode::NOT_FOUND,
            "この家計簿の負担割合を管理できません。",
        ),
        MemberAllocationError::Conflict => (
            StatusCode::CONFLICT,
            "同じ日の設定があるか、設定が更新されています。再読み込みして確認してください。",
        ),
        MemberAllocationError::Started => (
            StatusCode::CONFLICT,
            "適用済みの設定は変更・取り消しできません。新しい設定を追加してください。",
        ),
        MemberAllocationError::Unchanged => {
            (StatusCode::BAD_REQUEST, "負担割合に変更がありません。")
        }
        MemberAllocationError::Database(_) | MemberAllocationError::Pool(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "負担割合を保存できませんでした。",
        ),
    };
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"message": message})),
    )
        .into_response()
}
