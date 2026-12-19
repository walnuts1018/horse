use std::sync::Arc;

use async_graphql::{Context, Enum, Error, ID, InputObject, Result, SimpleObject};
use bookkeeping_application::payment_identifiers::{
    ManagePaymentIdentifiers, PaymentIdentifier, PaymentIdentifiers, PaymentIdentifiersError,
};
use bookkeeping_domain::purchase_payer::{PaymentIdentifierOwner, PurchasePayer};
use uuid::Uuid;

use crate::{actor, decode_household_id, internal_error, node_id};

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
pub enum PaymentIdentifierPayer {
    Member,
    Shared,
    Unknown,
}

#[derive(SimpleObject)]
pub struct PaymentIdentifierSetting {
    id: ID,
    label: String,
    payer: PaymentIdentifierPayer,
    member_id: Option<ID>,
    used_by_member_id: Option<ID>,
}

#[derive(InputObject)]
pub struct SavePaymentIdentifierInput {
    household_id: ID,
    id: Option<ID>,
    label: String,
    payer: PaymentIdentifierPayer,
    member_id: Option<ID>,
    used_by_member_id: Option<ID>,
}

impl From<PaymentIdentifier> for PaymentIdentifierSetting {
    fn from(identifier: PaymentIdentifier) -> Self {
        let (payer, member_id) = match identifier.owner.payer {
            PurchasePayer::Member(id) => (PaymentIdentifierPayer::Member, Some(id)),
            PurchasePayer::Shared => (PaymentIdentifierPayer::Shared, None),
            PurchasePayer::Unknown => (PaymentIdentifierPayer::Unknown, None),
        };
        let member_node = |id| node_id::encode_uuid("Member", id);
        Self {
            id: node_id::encode_uuid("PaymentIdentifier", identifier.id),
            label: identifier.label,
            payer,
            member_id: member_id.map(member_node),
            used_by_member_id: identifier.owner.used_by_member_id.map(member_node),
        }
    }
}

pub async fn list(ctx: &Context<'_>, household_id: ID) -> Result<Vec<PaymentIdentifierSetting>> {
    let scope = scope(ctx, &household_id)?;
    let settings = service(ctx)?.list(scope).await.map_err(user_error)?;
    Ok(settings.into_iter().map(Into::into).collect())
}

pub async fn save(
    ctx: &Context<'_>,
    input: SavePaymentIdentifierInput,
) -> Result<PaymentIdentifierSetting> {
    let scope = scope(ctx, &input.household_id)?;
    let id = input.id.map(identifier_id).transpose()?;
    let member_id = input.member_id.map(member_id).transpose()?;
    let payer = match (input.payer, member_id) {
        (PaymentIdentifierPayer::Member, Some(id)) => PurchasePayer::Member(id),
        (PaymentIdentifierPayer::Shared, None) => PurchasePayer::Shared,
        (PaymentIdentifierPayer::Unknown, None) => PurchasePayer::Unknown,
        _ => return Err(Error::new("支払い元を選んでください")),
    };
    let owner = PaymentIdentifierOwner {
        payer,
        used_by_member_id: input.used_by_member_id.map(self::member_id).transpose()?,
    };
    service(ctx)?
        .save(scope, id, input.label, owner)
        .await
        .map(Into::into)
        .map_err(user_error)
}

pub async fn delete(ctx: &Context<'_>, household_id: ID, id: ID) -> Result<bool> {
    let scope = scope(ctx, &household_id)?;
    service(ctx)?
        .delete(scope, identifier_id(id)?)
        .await
        .map_err(user_error)?;
    Ok(true)
}

fn scope(ctx: &Context<'_>, household_id: &ID) -> Result<ManagePaymentIdentifiers> {
    Ok(ManagePaymentIdentifiers {
        household_id: decode_household_id(household_id)?,
        actor_id: actor(ctx)?.0,
    })
}

fn service<'a>(ctx: &'a Context<'_>) -> Result<&'a Arc<dyn PaymentIdentifiers>> {
    ctx.data::<Arc<dyn PaymentIdentifiers>>()
}

fn identifier_id(id: ID) -> Result<Uuid> {
    node_id::decode_uuid(id.as_str(), "PaymentIdentifier")
        .map_err(|()| Error::new("決済ラベルが見つかりません"))
}

fn member_id(id: ID) -> Result<Uuid> {
    node_id::decode_uuid(id.as_str(), "Member")
        .map_err(|()| Error::new("有効なメンバーを選んでください"))
}

fn user_error(error: PaymentIdentifiersError) -> Error {
    match error {
        PaymentIdentifiersError::NotFound => Error::new("決済ラベルを管理できません"),
        PaymentIdentifiersError::InvalidLabel => Error::new("ラベルは1〜120文字で入力してください"),
        PaymentIdentifiersError::InvalidMember => Error::new("有効なメンバーを選んでください"),
        PaymentIdentifiersError::DuplicateLabel => Error::new("同じラベルが登録されています"),
        PaymentIdentifiersError::Infrastructure(reason) => internal_error(reason),
    }
}
