use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_domain::purchase_payer::PurchasePayer;
use cross_context_postgres::{
    mcp_purchase_correction_proposals::{self, CorrectionProposalError, CorrectionProposalInput},
    recorded_purchase_adjustment::read_recorded_purchase_baseline,
    selective_purchase_correction::{self as selective, CorrectionPatch},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal, decode_relay_uuid, encode_relay_uuid};

pub(super) async fn read(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let row = match read_recorded_purchase_baseline(&state.pool, principal.member_id, purchase_id)
        .await
    {
        Ok(row) => row,
        Err(WorkflowFailure::NotFound) => return StatusCode::NOT_FOUND.into_response(),
        Err(WorkflowFailure::Conflict | WorkflowFailure::Decision(_)) => {
            return StatusCode::CONFLICT.into_response();
        }
        Err(WorkflowFailure::Infrastructure(error)) => {
            tracing::warn!(%error, "Purchase correction baseline unavailable");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let editable =
        match selective::editable_purchase(&state.pool, principal.member_id, purchase_id).await {
            Ok(Some(editable)) if editable.record.revision == row.revision => {
                let details = editable.record;
                Some(json!({
                    "timeOnly": editable.time_only,
                    "merchant": details.merchant,
                    "occurredAt": details.occurred_at,
                    "datePrecision": details.date_precision,
                    "items": details.items.into_iter().map(|item| json!({
                        "id": encode_relay_uuid("PurchaseItem",item.id),
                        "name":item.name,
                        "categoryId":item.category_id.map(|id|encode_relay_uuid("Category",id)),
                        "amountYen":item.amount_yen,
                        "memberAllocations":item.member_allocations.into_iter().map(|share|json!({
                            "memberId":encode_relay_uuid("Member",share.member_id),
                            "weight":share.weight,"amountYen":share.amount_yen
                        })).collect::<Vec<_>>()
                    })).collect::<Vec<_>>(),
                }))
            }
            Ok(Some(_)) => return StatusCode::CONFLICT.into_response(),
            Ok(None) => None,
            Err(error) => return draft_error(error),
        };
    let payer = match row.payer {
        PurchasePayer::Member(id) => {
            json!({"kind": "MEMBER", "memberId": encode_relay_uuid("Member", id)})
        }
        PurchasePayer::Shared => json!({"kind": "SHARED"}),
        PurchasePayer::Unknown => json!({"kind": "UNKNOWN"}),
    };
    let mut body = json!({
        "revision": row.revision,
        "payer": payer,
        "totalYen": row.total_yen,
        "memberAmounts": row.member_amounts.into_iter().map(|(id, amount)| {
            json!({"memberId": encode_relay_uuid("Member", id), "amountYen": amount})
        }).collect::<Vec<_>>(),
    });
    if let Some(editable) = editable {
        body["editable"] = editable;
    }
    ([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CorrectionDraft {
    expected_revision: i64,
    idempotency_key: String,
    reason: String,
    patch: Value,
}

pub(super) async fn draft(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(draft): Json<CorrectionDraft>,
) -> Response {
    let Some(purchase_id) = decode_relay_uuid(&id, "Purchase") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let reason = draft.reason.trim();
    if draft.expected_revision < 1
        || !(1..=500).contains(&reason.chars().count())
        || reason.chars().any(char::is_control)
        || !(1..=200).contains(&draft.idempotency_key.len())
        || draft.idempotency_key.trim() != draft.idempotency_key
        || draft.idempotency_key.chars().any(char::is_control)
    {
        return draft_error(selective::Error::Invalid);
    }
    let mut raw = draft.patch;
    if translate_ids(&mut raw).is_err() {
        return draft_error(selective::Error::Invalid);
    }
    let patch: CorrectionPatch = match serde_json::from_value(raw) {
        Ok(patch) => patch,
        Err(_) => return draft_error(selective::Error::Invalid),
    };
    let (household_id, mut proposed) = match selective::inspect(
        &state.pool,
        principal.member_id,
        purchase_id,
        draft.expected_revision,
        patch.clone(),
    )
    .await
    {
        Ok(proposed) => proposed,
        Err(error) => return draft_error(error),
    };
    proposed["webPatch"] = json!(patch);
    match mcp_purchase_correction_proposals::record(
        &state.pool,
        CorrectionProposalInput {
            household_id,
            actor_id: principal.member_id,
            purchase_id,
            expected_revision: draft.expected_revision,
            idempotency_key: draft.idempotency_key,
            reason: reason.to_owned(),
            proposed,
            member_ids: patch.member_ids(),
            category_ids: patch.category_ids(),
            item_ids: patch.item_ids(),
        },
    )
    .await
    {
        Ok(proposal_id) => (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(json!({"proposalId":proposal_id})),
        )
            .into_response(),
        Err(error) => draft_error(match error {
            CorrectionProposalError::NotFound => selective::Error::NotFound,
            CorrectionProposalError::Conflict => selective::Error::Conflict,
            CorrectionProposalError::InvalidReference => selective::Error::Invalid,
            CorrectionProposalError::Blocked(reason) => selective::Error::Blocked(reason),
            CorrectionProposalError::Persistence => selective::Error::Persistence,
        }),
    }
}

fn canonical(value: &mut Value, kind: &str) -> Result<(), ()> {
    let value_str = value.as_str().ok_or(())?;
    let id = decode_relay_uuid(value_str, kind)
        .or_else(|| Uuid::parse_str(value_str).ok())
        .filter(|id| !id.is_nil())
        .ok_or(())?;
    *value = json!(id);
    Ok(())
}

fn weights(values: &mut Value) -> Result<(), ()> {
    for member in values.as_array_mut().ok_or(())? {
        let id = member.get_mut("memberId").ok_or(())?;
        canonical(id, "Member")?;
    }
    Ok(())
}

fn translate_ids(input: &mut Value) -> Result<(), ()> {
    if let Some(member) = input
        .get_mut("payer")
        .and_then(|payer| payer.get_mut("memberId"))
    {
        canonical(member, "Member")?;
    }
    if let Some(all) = input.get_mut("allMemberAllocations") {
        weights(all)?;
    }
    if let Some(items) = input.get_mut("items") {
        for item in items.as_array_mut().ok_or(())? {
            canonical(item.get_mut("id").ok_or(())?, "PurchaseItem")?;
            if let Some(category) = item
                .get_mut("categoryId")
                .filter(|category| !category.is_null())
            {
                canonical(category, "Category")?;
            }
            if let Some(shares) = item.get_mut("memberAllocations") {
                weights(shares)?;
            }
        }
    }
    Ok(())
}

fn draft_error(error: selective::Error) -> Response {
    let (status, message) = match error {
        selective::Error::NotFound => (StatusCode::NOT_FOUND, "会計が見つかりません。"),
        selective::Error::Conflict => (
            StatusCode::CONFLICT,
            "会計の版か精算の条件が変わりました。開き直してください。",
        ),
        selective::Error::Invalid => (
            StatusCode::BAD_REQUEST,
            "変更した項目と負担割合を確認してください。変更がない場合は訂正できません。",
        ),
        selective::Error::CancellationUnavailable => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "締め済みの期間、統合済みの会計、または旧方式の記録は取り消せません。",
        ),
        selective::Error::Blocked(reason) => (StatusCode::CONFLICT, reason.japanese()),
        selective::Error::Persistence => (
            StatusCode::SERVICE_UNAVAILABLE,
            "訂正を処理できませんでした。",
        ),
    };
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"error":message})),
    )
        .into_response()
}
