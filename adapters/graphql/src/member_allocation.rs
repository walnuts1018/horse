use std::sync::Arc;

use async_graphql::{Context, ID, InputObject, Result, SimpleObject, Union};
use household_application::member_allocation::{
    MemberAllocationDefaults, MemberAllocationDefaultsFailure, MemberAllocationWeight,
};

use crate::{Actor, MutationErrorCode, policy_mutations::Date};

#[derive(Clone, Debug, InputObject, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberAllocationInput {
    pub member_id: ID,
    pub weight: i32,
}

#[derive(Clone, Debug, InputObject)]
pub struct SetMemberAllocationDefaultsInput {
    household_id: ID,
    effective_from: Date,
    allocations: Vec<MemberAllocationInput>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct MemberAllocationEntry {
    member_id: ID,
    weight: i32,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetMemberAllocationDefaultsSuccess {
    effective_from: Date,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetMemberAllocationDefaultsUserError {
    pub(crate) code: MutationErrorCode,
    pub(crate) message: String,
}

#[derive(Clone, Debug, Union)]
pub enum SetMemberAllocationDefaultsResult {
    Success(SetMemberAllocationDefaultsSuccess),
    Error(SetMemberAllocationDefaultsUserError),
}

#[derive(Clone, Debug, SimpleObject)]
pub struct MemberAllocationRevision {
    effective_from: Date,
    version: crate::Long,
    allocations: Vec<MemberAllocationHistoryEntry>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct MemberAllocationHistoryEntry {
    member_id: ID,
    member_name: String,
    weight: i32,
}

pub async fn history(ctx: &Context<'_>, household_id: ID) -> Result<Vec<MemberAllocationRevision>> {
    let actor = ctx.data::<Actor>()?;
    let household_id = crate::decode_household_id(&household_id)?;
    let defaults = ctx.data::<Arc<dyn MemberAllocationDefaults>>()?;
    Ok(defaults
        .history(actor.0, household_id)
        .await
        .map_err(|failure| match failure {
            MemberAllocationDefaultsFailure::Infrastructure(error) => crate::internal_error(error),
            _ => async_graphql::Error::new("家計簿が見つかりません"),
        })?
        .into_iter()
        .map(|revision| MemberAllocationRevision {
            effective_from: Date(revision.effective_from),
            version: crate::Long(revision.version),
            allocations: revision
                .allocations
                .into_iter()
                .map(|(allocation, member_name)| MemberAllocationHistoryEntry {
                    member_id: crate::node_id::encode(
                        crate::node_id::NodeKind::Member,
                        allocation.member_id,
                    ),
                    member_name,
                    weight: allocation.weight,
                })
                .collect(),
        })
        .collect())
}

pub async fn effective_at(
    ctx: &Context<'_>,
    household_id: ID,
    date: Date,
) -> Result<Vec<MemberAllocationEntry>> {
    let actor = ctx.data::<Actor>()?;
    let household_id = crate::decode_household_id(&household_id)?;
    let defaults = ctx.data::<Arc<dyn MemberAllocationDefaults>>()?;
    Ok(defaults
        .effective_at(actor.0, household_id, date.0)
        .await
        .map_err(|failure| match failure {
            MemberAllocationDefaultsFailure::Infrastructure(error) => crate::internal_error(error),
            _ => async_graphql::Error::new("家計簿が見つかりません"),
        })?
        .into_iter()
        .map(|allocation| MemberAllocationEntry {
            member_id: crate::node_id::encode(
                crate::node_id::NodeKind::Member,
                allocation.member_id,
            ),
            weight: allocation.weight,
        })
        .collect())
}

pub async fn set(
    ctx: &Context<'_>,
    input: SetMemberAllocationDefaultsInput,
) -> Result<SetMemberAllocationDefaultsResult> {
    let actor = ctx.data::<Actor>()?;
    let household_id = crate::decode_household_id(&input.household_id)?;
    let allocations = input
        .allocations
        .into_iter()
        .map(|value| {
            Ok(MemberAllocationWeight {
                member_id: crate::node_id::decode(
                    value.member_id.as_str(),
                    crate::node_id::NodeKind::Member,
                )
                .map_err(|_| async_graphql::Error::new("メンバーIDが無効です"))?,
                weight: value.weight,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let defaults = ctx.data::<Arc<dyn MemberAllocationDefaults>>()?;
    match defaults
        .set(actor.0, household_id, input.effective_from.0, allocations)
        .await
    {
        Ok(()) => Ok(SetMemberAllocationDefaultsResult::Success(
            SetMemberAllocationDefaultsSuccess {
                effective_from: input.effective_from,
            },
        )),
        Err(MemberAllocationDefaultsFailure::Infrastructure(error)) => {
            Err(crate::internal_error(error))
        }
        Err(failure) => {
            let (code, message) = match failure {
                MemberAllocationDefaultsFailure::Invalid => (
                    MutationErrorCode::BadInput,
                    "メンバーと負担割合を確認してください",
                ),
                _ => (MutationErrorCode::NotFound, "家計簿が見つかりません"),
            };
            Ok(SetMemberAllocationDefaultsResult::Error(
                SetMemberAllocationDefaultsUserError {
                    code,
                    message: message.to_owned(),
                },
            ))
        }
    }
}
