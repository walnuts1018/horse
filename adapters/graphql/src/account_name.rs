use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use bookkeeping_application::{
    account_name::{RenameAccountHandler, RenameAccountRequest},
    workflow_failure::WorkflowFailure,
};
use std::sync::Arc;

use crate::{
    MutationErrorCode,
    account_mutations::{AccountKind, AccountObject},
};

#[derive(InputObject)]
pub struct RenameAccountInput {
    account_id: ID,
    expected_name: String,
    name: String,
}

#[derive(SimpleObject)]
pub struct RenameAccountSuccess {
    result: AccountObject,
}

#[derive(SimpleObject)]
pub struct RenameAccountUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum RenameAccountResult {
    Success(RenameAccountSuccess),
    UserError(RenameAccountUserError),
}

pub async fn rename_account(
    ctx: &Context<'_>,
    input: RenameAccountInput,
) -> Result<RenameAccountResult> {
    let actor = crate::actor(ctx)?;
    let Ok(account_id) = crate::card_last4::decode_node_id(&input.account_id, "Account") else {
        return Ok(user_error(MutationErrorCode::BadInput).into());
    };
    let account = match ctx
        .data::<Arc<dyn RenameAccountHandler>>()?
        .handle(RenameAccountRequest {
            actor_id: actor.0,
            account_id,
            expected_name: input.expected_name,
            name: input.name,
        })
        .await
    {
        Ok(account) => account,
        Err(WorkflowFailure::Decision(())) => {
            return Ok(user_error(MutationErrorCode::BadInput).into());
        }
        Err(WorkflowFailure::NotFound) => return Ok(user_error(MutationErrorCode::NotFound).into()),
        Err(WorkflowFailure::Conflict) => return Ok(user_error(MutationErrorCode::Conflict).into()),
        Err(WorkflowFailure::Infrastructure(error)) => return Err(crate::internal_error(error)),
    };
    let kind = match account.kind.as_str() {
        "BANK" => AccountKind::Bank,
        "CASH" => AccountKind::Cash,
        "CARD" => AccountKind::Card,
        "OTHER" => AccountKind::Other,
        _ => return Err(crate::internal_error("invalid persisted account kind")),
    };
    Ok(RenameAccountSuccess {
        result: AccountObject {
            id: crate::catalog_mutations::encode_node_id("Account", &account.id.to_string())
                .map_err(crate::internal_error)?,
            name: account.name,
            kind,
            card_last4: account.card_last4,
            pool_id: account
                .pool_id
                .map(|pool| crate::catalog_mutations::encode_node_id("Pool", &pool.to_string()))
                .transpose()
                .map_err(crate::internal_error)?,
        },
    }
    .into())
}

fn user_error(code: MutationErrorCode) -> RenameAccountUserError {
    let message = match code {
        MutationErrorCode::BadInput => "口座・カード名を確認してください。",
        MutationErrorCode::Conflict => {
            "口座・カード名が変更されています。読み直してから再試行してください。"
        }
        MutationErrorCode::NotFound => "対象が見つかりません。",
    };
    RenameAccountUserError {
        code,
        message: message.to_owned(),
    }
}
