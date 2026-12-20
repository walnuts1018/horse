use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use household_application::membership::{
    DeleteHouseholdCommand, HouseholdMembershipHandler, LeaveHouseholdCommand,
    MembershipHandlerError, RemoveHouseholdMemberCommand, RenameHouseholdCommand,
    RenameHouseholdMemberCommand, TransferOwnerCommand,
};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Debug, InputObject)]
pub struct LeaveHouseholdInput {
    household_id: ID,
}

#[derive(Clone, Debug, InputObject)]
pub struct DeleteHouseholdInput {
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
pub struct RenameHouseholdMemberInput {
    household_id: ID,
    member_id: ID,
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
pub struct DeleteHouseholdSuccess {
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
pub struct RenameHouseholdMemberSuccess {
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
pub struct DeleteHouseholdUserError {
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
pub struct RenameHouseholdMemberUserError {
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
pub enum DeleteHouseholdResult {
    Success(DeleteHouseholdSuccess),
    UserError(DeleteHouseholdUserError),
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
pub enum RenameHouseholdMemberResult {
    Success(RenameHouseholdMemberSuccess),
    UserError(RenameHouseholdMemberUserError),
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

pub async fn delete_household(
    ctx: &Context<'_>,
    input: DeleteHouseholdInput,
) -> Result<DeleteHouseholdResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(delete_error(crate::MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .delete_household(DeleteHouseholdCommand {
            actor_id: actor.0.to_string(),
            household_id: household_id.to_string(),
        })
        .await
    {
        Ok(deleted) => Ok(DeleteHouseholdSuccess {
            household_id: encode_node_id("Household", &deleted)?.into(),
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(delete_error(code).into()),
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
    _input: AddHouseholdMemberInput,
) -> Result<AddHouseholdMemberResult> {
    crate::actor(ctx)?;
    Ok(AddHouseholdMemberUserError {
        code: crate::MutationErrorCode::BadInput,
        message: "招待リンクからメンバーを追加してください。".into(),
    }
    .into())
}

pub async fn rename_household_member(
    ctx: &Context<'_>,
    input: RenameHouseholdMemberInput,
) -> Result<RenameHouseholdMemberResult> {
    let actor = crate::actor(ctx)?;
    let household_id = match crate::decode_household_id(&input.household_id) {
        Ok(id) => id,
        Err(_) => return Ok(rename_member_error(crate::MutationErrorCode::BadInput).into()),
    };
    let Ok(member_id) = decode_node_id(&input.member_id, "Member") else {
        return Ok(rename_member_error(crate::MutationErrorCode::BadInput).into());
    };
    match ctx
        .data::<Arc<dyn HouseholdMembershipHandler>>()?
        .rename_member(RenameHouseholdMemberCommand {
            actor_id: actor.0.to_string(),
            household_id: household_id.to_string(),
            member_id: member_id.to_string(),
            display_name: input.display_name,
            expected_revision: None,
        })
        .await
    {
        Ok(added) => Ok(RenameHouseholdMemberSuccess {
            household_id: encode_node_id("Household", &added.household_id)?.into(),
            member_id: encode_node_id("Member", &added.member_id)?.into(),
            display_name: added.display_name,
        }
        .into()),
        Err(error) => match user_error_code(&error) {
            Some(code) => Ok(rename_member_error(code).into()),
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
            expected_revision: None,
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
    crate::node_id::decode_uuid(value.as_str(), expected_kind)
}

fn encode_node_id(kind: &str, raw_id: &str) -> Result<String> {
    crate::node_id::try_encode_str(kind, raw_id)
        .map(|id| id.0)
        .map_err(|()| crate::internal_error("invalid node ID"))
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

fn delete_error(code: crate::MutationErrorCode) -> DeleteHouseholdUserError {
    DeleteHouseholdUserError {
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

fn rename_member_error(code: crate::MutationErrorCode) -> RenameHouseholdMemberUserError {
    RenameHouseholdMemberUserError {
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
