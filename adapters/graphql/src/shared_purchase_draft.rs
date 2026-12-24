use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use bookkeeping_application::purchase_mutations::{
    SharedPurchaseDraft as ApplicationSharedPurchaseDraft, SharedPurchaseDraftError,
};
use bookkeeping_domain::purchase_commands::MAX_SHARED_PURCHASE_DRAFT_INPUT_BYTES;
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

use crate::{
    DateTime, MutationErrorCode, internal_error,
    node_id::{self, NodeKind},
};

#[derive(Clone, Debug, SimpleObject)]
#[graphql(rename_fields = "camelCase")]
pub struct SharedPurchaseDraft {
    pub id: ID,
    pub household_id: ID,
    pub revision: i32,
    pub payload: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Clone, Debug, InputObject)]
#[graphql(rename_fields = "camelCase")]
pub struct CreateSharedPurchaseDraftInput {
    pub household_id: ID,
    pub payload: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CreateSharedPurchaseDraftSuccess {
    pub result: SharedPurchaseDraft,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SharedPurchaseDraftUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum CreateSharedPurchaseDraftResult {
    Success(CreateSharedPurchaseDraftSuccess),
    UserError(SharedPurchaseDraftUserError),
}

#[derive(Clone, Debug, InputObject)]
#[graphql(rename_fields = "camelCase")]
pub struct UpdateSharedPurchaseDraftInput {
    pub id: ID,
    pub expected_revision: i32,
    pub payload: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateSharedPurchaseDraftSuccess {
    pub result: SharedPurchaseDraft,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateSharedPurchaseDraftConflict {
    pub code: MutationErrorCode,
    pub message: String,
    pub draft: SharedPurchaseDraft,
}

#[derive(Union)]
pub enum UpdateSharedPurchaseDraftResult {
    Success(UpdateSharedPurchaseDraftSuccess),
    Conflict(UpdateSharedPurchaseDraftConflict),
    UserError(SharedPurchaseDraftUserError),
}

pub async fn shared_purchase_draft(
    ctx: &Context<'_>,
    id: ID,
) -> Result<Option<SharedPurchaseDraft>> {
    let actor = crate::actor(ctx)?;
    let Ok(draft_id) = Uuid::parse_str(id.as_str()) else {
        return Ok(None);
    };
    match ctx
        .data::<Arc<dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler>>()?
        .get_shared_draft(actor.0, draft_id)
        .await
    {
        Ok(draft) => graphql_draft(draft).map(Some),
        Err(SharedPurchaseDraftError::NotFound | SharedPurchaseDraftError::BadInput) => Ok(None),
        Err(error @ SharedPurchaseDraftError::Infrastructure(_)) => {
            Err(internal_error(format!("{error:?}")))
        }
    }
}

pub async fn create_shared_purchase_draft(
    ctx: &Context<'_>,
    input: CreateSharedPurchaseDraftInput,
) -> Result<CreateSharedPurchaseDraftResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(shared_draft_error(MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler>>()?
        .create_shared_draft(actor.0, household_id, decode_draft_ids(input.payload))
        .await
    {
        Ok(draft) => Ok(CreateSharedPurchaseDraftSuccess {
            result: graphql_draft(draft)?,
        }
        .into()),
        Err(error) => match mutation_error(&error) {
            Some(error) => Ok(error.into()),
            None => Err(internal_error(error)),
        },
    }
}

pub async fn update_shared_purchase_draft(
    ctx: &Context<'_>,
    input: UpdateSharedPurchaseDraftInput,
) -> Result<UpdateSharedPurchaseDraftResult> {
    let actor = crate::actor(ctx)?;
    let draft_id = match Uuid::parse_str(input.id.as_str()) {
        Ok(id) if !id.is_nil() => id,
        _ => return Ok(shared_draft_update_error(MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn bookkeeping_application::purchase_mutations::PurchaseMutationHandler>>()?
        .update_shared_draft(
            actor.0,
            draft_id,
            i64::from(input.expected_revision),
            decode_draft_ids(input.payload),
        )
        .await
    {
        Ok(result) if result.conflict => Ok(UpdateSharedPurchaseDraftConflict {
            code: MutationErrorCode::Conflict,
            message: "最新の状態を読み込んでから再試行してください。".to_owned(),
            draft: graphql_draft(result.draft)?,
        }
        .into()),
        Ok(result) => Ok(UpdateSharedPurchaseDraftSuccess {
            result: graphql_draft(result.draft)?,
        }
        .into()),
        Err(error) => match mutation_error(&error) {
            Some(error) => Ok(error.into()),
            None => Err(internal_error(error)),
        },
    }
}

fn graphql_draft(value: ApplicationSharedPurchaseDraft) -> Result<SharedPurchaseDraft> {
    let revision = i32::try_from(value.revision).map_err(internal_error)?;
    Ok(SharedPurchaseDraft {
        id: ID(value.id.to_string()),
        household_id: crate::encode_household_id(value.household_id),
        revision,
        payload: map_draft_ids(value.payload, |kind, raw| {
            node_id::try_encode_str(kind.as_str(), raw)
                .ok()
                .map(|id| id.to_string())
        }),
        created_at: value.created_at.into(),
        updated_at: value.updated_at.into(),
    })
}

fn decode_draft_ids(payload: String) -> String {
    map_draft_ids(payload, |kind, encoded| {
        node_id::decode(encoded, kind).ok().map(|id| id.to_string())
    })
}

fn map_draft_ids(payload: String, map_id: impl Fn(NodeKind, &str) -> Option<String>) -> String {
    if payload.len() > MAX_SHARED_PURCHASE_DRAFT_INPUT_BYTES {
        return payload;
    }
    let Ok(mut draft) = serde_json::from_str::<Value>(&payload) else {
        return payload;
    };
    let field = |parent: &mut Value, name: &str, kind| {
        if let Some(Value::String(id)) = parent.get_mut(name)
            && let Some(mapped) = map_id(kind, id)
        {
            *id = mapped;
        }
    };
    let member_allocations = |parent: &mut Value| {
        for allocation in draft_rows(parent.get_mut("memberAllocations")) {
            field(allocation, "memberId", NodeKind::Member);
        }
    };
    field(&mut draft, "categoryId", NodeKind::Category);
    field(
        &mut draft,
        "selectedProductVariantId",
        NodeKind::ProductVariant,
    );
    field(&mut draft, "paymentAccountId", NodeKind::Account);
    for payment in draft_rows(draft.get_mut("paymentAllocations")) {
        field(payment, "paymentAccountId", NodeKind::Account);
    }
    if let Some(recording) = draft.get_mut("recording") {
        if let Some(payer) = recording.get_mut("payer") {
            field(payer, "memberId", NodeKind::Member);
        }
        member_allocations(recording);
    }
    for item in draft_rows(draft.get_mut("items")) {
        field(item, "categoryId", NodeKind::Category);
        field(item, "productVariantId", NodeKind::ProductVariant);
        member_allocations(item);
        for allocation in draft_rows(item.get_mut("allocations")) {
            field(allocation, "poolId", NodeKind::Pool);
        }
    }
    draft.to_string()
}

fn draft_rows(value: Option<&mut Value>) -> impl Iterator<Item = &mut Value> {
    value.and_then(Value::as_array_mut).into_iter().flatten()
}

fn mutation_error(error: &SharedPurchaseDraftError) -> Option<SharedPurchaseDraftUserError> {
    let (code, message) = match error {
        SharedPurchaseDraftError::BadInput => {
            (MutationErrorCode::BadInput, "入力を確認してください。")
        }
        SharedPurchaseDraftError::NotFound => {
            (MutationErrorCode::NotFound, "対象が見つかりません。")
        }
        SharedPurchaseDraftError::Infrastructure(_) => return None,
    };
    Some(SharedPurchaseDraftUserError {
        code,
        message: message.to_owned(),
    })
}

fn shared_draft_error(code: MutationErrorCode) -> SharedPurchaseDraftUserError {
    SharedPurchaseDraftUserError {
        code,
        message: match code {
            MutationErrorCode::BadInput => "入力を確認してください。",
            MutationErrorCode::NotFound => "対象が見つかりません。",
            MutationErrorCode::Conflict => "最新の状態を読み込んでから再試行してください。",
        }
        .to_owned(),
    }
}

fn shared_draft_update_error(code: MutationErrorCode) -> SharedPurchaseDraftUserError {
    shared_draft_error(code)
}
