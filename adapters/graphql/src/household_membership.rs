use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use household_application::membership::{
    AddHouseholdMemberCommand, HouseholdMembershipHandler, LeaveHouseholdCommand,
    MembershipHandlerError, RemoveHouseholdMemberCommand, RenameHouseholdCommand,
    TransferOwnerCommand,
};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Debug, InputObject)]
pub struct LeaveHouseholdInput {
    household_id: ID,
}

#[derive(Clone, Debug, InputObject)]
pub struct RemoveHouseholdMemberInput {
    household_id: ID,
    member_id: ID,
}

#[derive(Clone, Debug, InputObject)]
pub struct TransferHouseholdOwnerInput {
    household_id: ID,
    new_owner_id: ID,
}

#[derive(Clone, Debug, InputObject)]
pub struct AddHouseholdMemberInput {
    household_id: ID,
    display_name: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct RenameHouseholdInput {
    household_id: ID,
    name: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct LeaveHouseholdSuccess {
    household_id: ID,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RemoveHouseholdMemberSuccess {
    household_id: ID,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct TransferHouseholdOwnerSuccess {
    household_id: ID,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct AddHouseholdMemberSuccess {
    household_id: ID,
    member_id: ID,
    display_name: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RenameHouseholdSuccess {
    household_id: ID,
    name: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct LeaveHouseholdUserError {
    pub code: crate::MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RemoveHouseholdMemberUserError {
    pub code: crate::MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct TransferHouseholdOwnerUserError {
    pub code: crate::MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct AddHouseholdMemberUserError {
    pub code: crate::MutationErrorCode,
    pub message: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RenameHouseholdUserError {
    pub code: crate::MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum LeaveHouseholdResult {
    Success(LeaveHouseholdSuccess),
    UserError(LeaveHouseholdUserError),
}

#[derive(Union)]
pub enum RemoveHouseholdMemberResult {
    Success(RemoveHouseholdMemberSuccess),
    UserError(RemoveHouseholdMemberUserError),
}

#[derive(Union)]
pub enum TransferHouseholdOwnerResult {
    Success(TransferHouseholdOwnerSuccess),
    UserError(TransferHouseholdOwnerUserError),
}

#[derive(Union)]
pub enum AddHouseholdMemberResult {
    Success(AddHouseholdMemberSuccess),
    UserError(AddHouseholdMemberUserError),
}

#[derive(Union)]
pub enum RenameHouseholdResult {
    Success(RenameHouseholdSuccess),
    UserError(RenameHouseholdUserError),
}

pub async fn leave_household(
    ctx: &Context<'_>,
    input: LeaveHouseholdInput,
) -> Result<LeaveHouseholdResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(leave_error(crate::MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .leave(LeaveHouseholdCommand {
            member_id: actor.0.to_string(),
            household_id: household_id.to_string(),
        })
        .await
    {
        Ok(change) => Ok(LeaveHouseholdSuccess {
            household_id: encode_node_id("Household", &change)?.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(leave_error(code).into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

pub async fn remove_household_member(
    ctx: &Context<'_>,
    input: RemoveHouseholdMemberInput,
) -> Result<RemoveHouseholdMemberResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(remove_error(crate::MutationErrorCode::BadInput).into()),
    };
    let member_id = match decode_node_id(&input.member_id, "Member") {
        Ok(id) => id,
        Err(()) => return Ok(remove_error(crate::MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .remove_member(RemoveHouseholdMemberCommand {
            actor_id: actor.0.to_string(),
            household_id: household_id.to_string(),
            member_id: member_id.to_string(),
        })
        .await
    {
        Ok(change) => Ok(RemoveHouseholdMemberSuccess {
            household_id: encode_node_id("Household", &change)?.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(remove_error(code).into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

pub async fn transfer_household_owner(
    ctx: &Context<'_>,
    input: TransferHouseholdOwnerInput,
) -> Result<TransferHouseholdOwnerResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(transfer_error(crate::MutationErrorCode::BadInput).into()),
    };
    let new_owner_id = match decode_node_id(&input.new_owner_id, "Member") {
        Ok(id) => id,
        Err(()) => return Ok(transfer_error(crate::MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .transfer_owner(TransferOwnerCommand {
            actor_id: actor.0.to_string(),
            household_id: household_id.to_string(),
            new_owner_id: new_owner_id.to_string(),
        })
        .await
    {
        Ok(change) => Ok(TransferHouseholdOwnerSuccess {
            household_id: encode_node_id("Household", &change)?.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(transfer_error(code).into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

pub async fn add_household_member(
    ctx: &Context<'_>,
    input: AddHouseholdMemberInput,
) -> Result<AddHouseholdMemberResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(add_member_error(crate::MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .add_member(AddHouseholdMemberCommand {
            actor_id: actor.0.to_string(),
            household_id: household_id.to_string(),
            display_name: input.display_name,
        })
        .await
    {
        Ok(added) => Ok(AddHouseholdMemberSuccess {
            household_id: encode_node_id("Household", &added.household_id)?.into(),
            member_id: encode_node_id("Member", &added.member_id)?.into(),
            display_name: added.display_name,
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(add_member_error(code).into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

pub async fn rename_household(
    ctx: &Context<'_>,
    input: RenameHouseholdInput,
) -> Result<RenameHouseholdResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(rename_error(crate::MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .rename_household(RenameHouseholdCommand {
            actor_id: actor.0.to_string(),
            household_id: household_id.to_string(),
            name: input.name,
        })
        .await
    {
        Ok(renamed) => Ok(RenameHouseholdSuccess {
            household_id: encode_node_id("Household", &renamed.household_id)?.into(),
            name: renamed.name,
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(rename_error(code).into()),
            None => Err(crate::internal_error(error)),
        },
    }
}

fn decode_node_id(value: &ID, expected_kind: &str) -> std::result::Result<Uuid, ()> {
    let bytes = URL_SAFE_NO_PAD.decode(value.as_str()).map_err(|_| ())?;
    let separator = bytes.iter().position(|byte| *byte == b':').ok_or(())?;
    let (kind, payload_with_separator) = bytes.split_at(separator);
    let payload = &payload_with_separator[1..];
    if kind != expected_kind.as_bytes() || payload.len() != 16 {
        return Err(());
    }
    let id = Uuid::from_slice(payload).map_err(|_| ())?;
    if id.is_nil() {
        return Err(());
    }
    Ok(id)
}

fn encode_node_id(kind: &str, raw_id: &str) -> Result<String> {
    let id = Uuid::parse_str(raw_id).map_err(crate::internal_error)?;
    if id.is_nil() {
        return Err(crate::internal_error("persisted node ID must not be nil"));
    }
    let mut payload = Vec::with_capacity(kind.len() + 17);
    payload.extend_from_slice(kind.as_bytes());
    payload.push(b':');
    payload.extend_from_slice(id.as_bytes());
    Ok(URL_SAFE_NO_PAD.encode(payload))
}

fn user_error_code(error: &MembershipHandlerError) -> Option<crate::MutationErrorCode> {
    match error {
        MembershipHandlerError::Decision(_) => Some(crate::MutationErrorCode::BadInput),
        MembershipHandlerError::NotFound => Some(crate::MutationErrorCode::NotFound),
        MembershipHandlerError::Conflict => Some(crate::MutationErrorCode::Conflict),
        MembershipHandlerError::Infrastructure(_) => None,
    }
}

fn error_message(code: crate::MutationErrorCode) -> String {
    match code {
        crate::MutationErrorCode::BadInput => "入力を確認してください。".to_owned(),
        crate::MutationErrorCode::Conflict => "メンバーの状態を確認してください。".to_owned(),
        crate::MutationErrorCode::NotFound => "対象が見つかりません。".to_owned(),
    }
}

fn leave_error(code: crate::MutationErrorCode) -> LeaveHouseholdUserError {
    LeaveHouseholdUserError {
        code,
        message: error_message(code),
    }
}

fn remove_error(code: crate::MutationErrorCode) -> RemoveHouseholdMemberUserError {
    RemoveHouseholdMemberUserError {
        code,
        message: error_message(code),
    }
}

fn transfer_error(code: crate::MutationErrorCode) -> TransferHouseholdOwnerUserError {
    TransferHouseholdOwnerUserError {
        code,
        message: error_message(code),
    }
}

fn add_member_error(code: crate::MutationErrorCode) -> AddHouseholdMemberUserError {
    AddHouseholdMemberUserError {
        code,
        message: error_message(code),
    }
}

fn rename_error(code: crate::MutationErrorCode) -> RenameHouseholdUserError {
    RenameHouseholdUserError {
        code,
        message: error_message(code),
    }
}
