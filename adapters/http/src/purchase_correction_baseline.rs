use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bookkeeping_application::workflow_failure::WorkflowFailure;
use bookkeeping_domain::purchase_payer::PurchasePayer;
use cross_context_postgres::{
    mcp_purchase_correction_proposals::{
        self, BatchProposal, BatchProposalError, CorrectionProposalError, CorrectionProposalInput,
        MAX_BATCH_PROPOSALS, ProposalActor,
    },
    recorded_purchase_adjustment::read_recorded_purchase_baseline,
    selective_purchase_correction::{self as selective, CorrectionPatch, ItemMetadataPatch},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{ApiState, SessionPrincipal, decode_relay_uuid, encode_relay_uuid, with_no_store};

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
    let editable = match selective::editable_purchase(&state.pool, principal.member_id, purchase_id)
        .await
    {
        Ok(Some(editable)) if editable.record.revision == row.revision => {
            let details = editable.record;
            Some(json!({
                "timeOnly": editable.time_only,
                "canCancelItems": details.recorded_adjustments.iter().all(|a| a.cancelled_item_id.is_some()),
                "merchant": details.merchant,
                "occurredAt": details.occurred_at,
                "datePrecision": details.date_precision,
                "items": details.items.into_iter().map(|item| json!({
                    "id": encode_relay_uuid("PurchaseItem",item.id),
                    "name":item.name,
                    "cancelled": details.recorded_adjustments.iter().any(|a| a.cancelled_item_id == Some(item.id)),
                    "categoryId":item.category_id.map(|id|encode_relay_uuid("Category",id)),
                    "amountYen":item.amount_yen,
                    "quantity":item.quantity_numerator.zip(item.quantity_denominator)
                        .zip(item.quantity_unit.as_deref())
                        .map(|((numerator, denominator), unit)| json!({ "numerator":numerator, "denominator":denominator, "unit":unit })),
                    "printedUnitPrice":item.printed_unit_price_yen.zip(item.printed_unit_price_quantity_numerator)
                        .zip(item.printed_unit_price_quantity_denominator).zip(item.printed_unit_price_unit.as_deref())
                        .map(|(((amount_yen, numerator), denominator), unit)| json!({
                            "amount_yen":amount_yen,
                            "basis": { "numerator":numerator, "denominator":denominator, "unit":unit }
                        })),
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
    item_replacement: Option<crate::mcp::update_purchase_tool::WebItemReplacement>,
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
    let Some(reason) = valid_reason(&draft.reason) else {
        return draft_error(selective::Error::Invalid);
    };
    if draft.expected_revision < 1
        || !(1..=200).contains(&draft.idempotency_key.len())
        || draft.idempotency_key.trim() != draft.idempotency_key
        || draft.idempotency_key.chars().any(char::is_control)
    {
        return draft_error(selective::Error::Invalid);
    }
    if let Some(replacement) = draft.item_replacement {
        if !draft
            .patch
            .as_object()
            .is_some_and(serde_json::Map::is_empty)
        {
            return draft_error(selective::Error::Invalid);
        }
        let current = match selective::editable_purchase(
            &state.pool,
            principal.member_id,
            purchase_id,
        )
        .await
        {
            Ok(Some(editable)) if editable.record.revision != draft.expected_revision => {
                return draft_error(selective::Error::Conflict);
            }
            Ok(Some(editable)) if !editable.time_only => editable.record,
            Ok(Some(_)) => {
                return draft_error(selective::Error::Blocked(
                    cross_context_postgres::purchase_correction_approvals::CorrectionBlock::RecordedAdjustments,
                ));
            }
            Ok(None) => return draft_error(selective::Error::NotFound),
            Err(error) => return draft_error(error),
        };
        let proposal = match crate::mcp::update_purchase_tool::prepare_web_item_replacement(
            replacement,
            &current,
            principal.member_id,
            reason.to_owned(),
            draft.idempotency_key,
        ) {
            Ok(proposal) => proposal,
            Err(error) => return draft_error(proposal_error(error)),
        };
        return saved_draft(mcp_purchase_correction_proposals::record(&state.pool, proposal).await);
    }
    if let Some(patch) = item_metadata_patch(&draft.patch) {
        let patch = match patch {
            Ok(patch) => patch,
            Err(error) => return draft_error(error),
        };
        let editable = match editable_revision(
            &state.pool,
            principal.member_id,
            purchase_id,
            draft.expected_revision,
        )
        .await
        {
            Ok(editable) => editable,
            Err(error) => return draft_error(error),
        };
        return saved_draft(
            mcp_purchase_correction_proposals::record(
                &state.pool,
                CorrectionProposalInput {
                    household_id: editable.record.household_id,
                    actor_id: principal.member_id,
                    purchase_id,
                    expected_revision: draft.expected_revision,
                    idempotency_key: draft.idempotency_key,
                    reason: reason.to_owned(),
                    proposed: json!({"itemMetadataPatch": &patch, "webPatch":null}),
                    member_ids: Vec::new(),
                    category_ids: patch.category_ids(),
                    item_ids: patch.item_ids(),
                },
            )
            .await,
        );
    }
    if let Some(id) = draft.patch.get("cancelItemId") {
        let item_id = id
            .as_str()
            .and_then(|id| decode_relay_uuid(id, "PurchaseItem"));
        let (Some(item_id), true) = (
            item_id,
            draft
                .patch
                .as_object()
                .is_some_and(|patch| patch.len() == 1),
        ) else {
            return draft_error(selective::Error::Invalid);
        };
        let editable = match editable_revision(
            &state.pool,
            principal.member_id,
            purchase_id,
            draft.expected_revision,
        )
        .await
        {
            Ok(editable) => editable,
            Err(error) => return draft_error(error),
        };
        return saved_draft(
            mcp_purchase_correction_proposals::record(
                &state.pool,
                CorrectionProposalInput {
                    household_id: editable.record.household_id,
                    actor_id: principal.member_id,
                    purchase_id,
                    expected_revision: draft.expected_revision,
                    idempotency_key: draft.idempotency_key,
                    reason: reason.to_owned(),
                    proposed: json!({"itemCancellationPatch":item_id, "webPatch":null}),
                    member_ids: Vec::new(),
                    category_ids: Vec::new(),
                    item_ids: vec![item_id],
                },
            )
            .await,
        );
    }
    let patch = match parse_patch(draft.patch) {
        Ok(patch) => patch,
        Err(error) => return draft_error(error),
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
    saved_draft(
        mcp_purchase_correction_proposals::record(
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
        .await,
    )
}

async fn editable_revision(
    pool: &horse_postgres_common::PgPool,
    member: Uuid,
    purchase: Uuid,
    revision: i64,
) -> Result<selective::EditablePurchase, selective::Error> {
    match selective::editable_purchase(pool, member, purchase).await? {
        Some(editable) if editable.record.revision == revision => Ok(editable),
        Some(_) => Err(selective::Error::Conflict),
        None => Err(selective::Error::NotFound),
    }
}

fn saved_draft(result: Result<Uuid, CorrectionProposalError>) -> Response {
    match result {
        Ok(proposal_id) => (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(json!({"proposalId":proposal_id})),
        )
            .into_response(),
        Err(error) => draft_error(proposal_error(error)),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CorrectionBatchDraft {
    household_id: String,
    idempotency_key: Uuid,
    reason: String,
    corrections: Vec<CorrectionBatchRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CorrectionBatchRow {
    purchase_id: String,
    expected_revision: i64,
    patch: Value,
}

pub(super) async fn bulk_draft(
    State(state): State<ApiState>,
    SessionPrincipal(principal): SessionPrincipal,
    Json(request): Json<CorrectionBatchDraft>,
) -> Response {
    with_no_store(bulk_web(&state.pool, principal.member_id, request).await)
}

pub(super) async fn bulk_web(
    pool: &horse_postgres_common::PgPool,
    member_id: Uuid,
    request: CorrectionBatchDraft,
) -> Response {
    let Some(household_id) = decode_relay_uuid(&request.household_id, "Household") else {
        return draft_error(selective::Error::NotFound);
    };
    let Some(reason) = valid_reason(&request.reason) else {
        return draft_error(selective::Error::Invalid);
    };
    if request.idempotency_key.is_nil()
        || !(1..=MAX_BATCH_PROPOSALS).contains(&request.corrections.len())
    {
        return draft_error(selective::Error::Invalid);
    }
    let mut edits = Vec::with_capacity(request.corrections.len());
    for (index, row) in request.corrections.into_iter().enumerate() {
        let Some(purchase_id) = decode_relay_uuid(&row.purchase_id, "Purchase") else {
            return draft_failure(selective::Error::NotFound, Some(index));
        };
        if row.expected_revision < 1 || row.patch.get("cancel").is_some() {
            return draft_failure(selective::Error::Invalid, Some(index));
        }
        let patch = match item_metadata_patch(&row.patch) {
            Some(patch) => patch.map(|item_metadata| WebBatchPatch::Metadata { item_metadata }),
            None => parse_patch(row.patch).map(WebBatchPatch::Fields),
        };
        let patch = match patch {
            Ok(patch) => patch,
            Err(error) => return draft_failure(error, Some(index)),
        };
        edits.push((purchase_id, row.expected_revision, patch));
    }
    if matches!(edits.as_slice(), [(_, _, WebBatchPatch::Fields(_))]) {
        return draft_error(selective::Error::Invalid);
    }
    let Ok(fingerprint_data) = serde_json::to_vec(&("web-field-corrections", reason, &edits))
    else {
        return draft_error(selective::Error::Persistence);
    };
    let fingerprint = Sha256::digest(fingerprint_data).into();
    let actor = ProposalActor {
        household_id,
        member_id,
    };
    let key = format!("web-field/{}", request.idempotency_key);
    let proposals = edits
        .into_iter()
        .map(|(purchase_id, expected_revision, patch)| {
            let (proposed, member_ids, category_ids, item_ids) = match patch {
                WebBatchPatch::Fields(patch) => (
                    json!({"webPatch": &patch, "webFieldBatch": true}),
                    patch.member_ids(),
                    patch.category_ids(),
                    patch.item_ids(),
                ),
                WebBatchPatch::Metadata { item_metadata } => (
                    json!({"itemMetadataPatch": &item_metadata, "webPatch": null}),
                    Vec::new(),
                    item_metadata.category_ids(),
                    item_metadata.item_ids(),
                ),
            };
            CorrectionProposalInput {
                household_id,
                actor_id: member_id,
                purchase_id,
                expected_revision,
                idempotency_key: key.clone(),
                reason: reason.to_owned(),
                proposed,
                member_ids,
                category_ids,
                item_ids,
            }
        })
        .collect();
    match mcp_purchase_correction_proposals::record_batch(
        pool, actor, key, fingerprint, proposals,
    )
    .await
    {
        Ok(proposals) => Json(json!({
            "proposals": proposals.into_iter().map(|BatchProposal { purchase_id, proposal_id }| json!({
                "purchase_id": encode_relay_uuid("Purchase", purchase_id),
                "proposal_id": proposal_id,
            })).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(BatchProposalError { index, error }) => draft_failure(proposal_error(error), index),
    }
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum WebBatchPatch {
    Metadata {
        #[serde(rename = "itemMetadata")]
        item_metadata: ItemMetadataPatch,
    },
    Fields(CorrectionPatch),
}

fn item_metadata_patch(raw: &Value) -> Option<Result<ItemMetadataPatch, selective::Error>> {
    let items = raw.get("itemMetadata")?;
    Some((|| {
        if !raw.as_object().is_some_and(|patch| patch.len() == 1) {
            return Err(selective::Error::Invalid);
        }
        let mut patch = json!({"items": items});
        translate_ids(&mut patch).map_err(|_| selective::Error::Invalid)?;
        serde_json::from_value(patch).map_err(|_| selective::Error::Invalid)
    })())
}

fn valid_reason(input: &str) -> Option<&str> {
    let reason = input.trim();
    ((1..=500).contains(&reason.chars().count()) && !reason.chars().any(char::is_control))
        .then_some(reason)
}

fn parse_patch(mut raw: Value) -> Result<CorrectionPatch, selective::Error> {
    translate_ids(&mut raw).map_err(|_| selective::Error::Invalid)?;
    serde_json::from_value(raw).map_err(|_| selective::Error::Invalid)
}

fn proposal_error(error: CorrectionProposalError) -> selective::Error {
    match error {
        CorrectionProposalError::NotFound => selective::Error::NotFound,
        CorrectionProposalError::Conflict => selective::Error::Conflict,
        CorrectionProposalError::InvalidReference => selective::Error::Invalid,
        CorrectionProposalError::Blocked(reason) => selective::Error::Blocked(reason),
        CorrectionProposalError::Persistence => selective::Error::Persistence,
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
    draft_failure(error, None)
}

fn draft_failure(error: selective::Error, index: Option<usize>) -> Response {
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
        Json(json!({"error": message, "correctionIndex": index})),
    )
        .into_response()
}
