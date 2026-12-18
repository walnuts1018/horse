use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use bookkeeping_application::{
    account_card_last4::{SetCardLast4Handler, SetCardLast4Request},
    workflow_failure::WorkflowFailure,
};
use std::sync::Arc;
use uuid::Uuid;

use crate::{
    MutationErrorCode,
    account_mutations::{AccountKind, AccountObject},
};

#[derive(Clone, Debug, InputObject)]
pub struct SetAccountCardLast4Input {
    account_id: ID,
    card_last4: Option<String>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetAccountCardLast4Success {
    result: AccountObject,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetAccountCardLast4UserError {
    pub code: MutationErrorCode,
    pub message: String,
}

#[derive(Union)]
pub enum SetAccountCardLast4Result {
    Success(SetAccountCardLast4Success),
    UserError(SetAccountCardLast4UserError),
}

pub async fn set_account_card_last4(
    ctx: &Context<'_>,
    input: SetAccountCardLast4Input,
) -> Result<SetAccountCardLast4Result> {
    let actor = crate::actor(ctx)?;
    let account_id = match decode_node_id(&input.account_id, "Account") {
        Ok(id) => id,
        Err(()) => return Ok(user_error(MutationErrorCode::BadInput).into()),
    };
    match ctx
        .data::<Arc<dyn SetCardLast4Handler>>()?
        .handle(SetCardLast4Request {
            actor_id: actor.0,
            account_id,
            card_last4: input.card_last4,
        })
        .await
    {
        Ok(account) => {
            let kind = match account.kind.as_str() {
                "BANK" => AccountKind::Bank,
                "CASH" => AccountKind::Cash,
                "CARD" => AccountKind::Card,
                "OTHER" => AccountKind::Other,
                _ => return Err(crate::internal_error("invalid persisted account kind")),
            };
            Ok(SetAccountCardLast4Success {
                result: AccountObject {
                    id: encode_node_id("Account", &account.id.to_string())?.into(),
                    name: account.name,
                    kind,
                    card_last4: account.card_last4,
                    pool_id: account
                        .pool_id
                        .map(|id| encode_node_id("Pool", &id.to_string()).map(Into::into))
                        .transpose()?,
                },
            }
            .into())
        }
        Err(error) => match error {
            WorkflowFailure::Decision(_) => Ok(user_error(MutationErrorCode::BadInput).into()),
            WorkflowFailure::NotFound => Ok(user_error(MutationErrorCode::NotFound).into()),
            WorkflowFailure::Conflict => Ok(user_error(MutationErrorCode::Conflict).into()),
            WorkflowFailure::Infrastructure(error) => Err(crate::internal_error(error)),
        },
    }
}

pub(crate) fn decode_node_id(value: &ID, expected_kind: &str) -> std::result::Result<Uuid, ()> {
    crate::node_id::decode_uuid(value.as_str(), expected_kind)
}

fn encode_node_id(kind: &str, raw_id: &str) -> Result<String> {
    crate::node_id::try_encode_str(kind, raw_id)
        .map(|id| id.0)
        .map_err(|()| crate::internal_error("invalid node ID"))
}

fn user_error(code: MutationErrorCode) -> SetAccountCardLast4UserError {
    let message = match code {
        MutationErrorCode::BadInput => "入力を確認してください。",
        MutationErrorCode::Conflict => "最新の状態を読み込んでから再試行してください。",
        MutationErrorCode::NotFound => "対象が見つかりません。",
    };
    SetAccountCardLast4UserError {
        code,
        message: message.to_owned(),
    }
}
