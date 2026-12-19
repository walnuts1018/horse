use std::sync::Arc;

use async_graphql::{Context, Error, ID, Result};
use household_application::membership::{
    HouseholdMembershipHandler, MembershipHandlerError, SetMcpPurchaseReviewPermission,
};

fn access_error(error: MembershipHandlerError) -> Error {
    match error {
        MembershipHandlerError::Infrastructure(detail) => crate::internal_error(detail),
        _ => Error::new("メンバーのレビュー権限を管理できません。"),
    }
}

pub(crate) async fn list(ctx: &Context<'_>, household_id: ID) -> Result<Vec<ID>> {
    let actor_id = crate::actor(ctx)?.0;
    let household_id = crate::decode_household_id(&household_id)
        .map_err(|_| Error::new("家計簿を指定してください。"))?;
    let port = ctx.data::<Arc<dyn HouseholdMembershipHandler>>()?;
    let enabled = port
        .list_mcp_purchase_review_permissions(household_id, actor_id)
        .await
        .map_err(access_error)?;
    Ok(enabled
        .into_iter()
        .map(|id| crate::node_id::encode_uuid("Member", id))
        .collect())
}

pub(crate) async fn set(
    ctx: &Context<'_>,
    household_id: ID,
    member_id: ID,
    enabled: bool,
) -> Result<bool> {
    let actor_id = crate::actor(ctx)?.0;
    let household_id = crate::decode_household_id(&household_id)
        .map_err(|_| Error::new("家計簿を指定してください。"))?;
    let member_id = crate::node_id::decode_member_id(member_id.as_str())
        .ok_or_else(|| Error::new("メンバーを指定してください。"))?;
    let port = ctx.data::<Arc<dyn HouseholdMembershipHandler>>()?;
    port.set_mcp_purchase_review_permission(SetMcpPurchaseReviewPermission {
        household_id,
        actor_id,
        member_id,
        enabled,
    })
    .await
    .map_err(access_error)?;
    Ok(enabled)
}
