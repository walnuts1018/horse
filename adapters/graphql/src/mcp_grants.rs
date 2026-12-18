use std::sync::Arc;

use async_graphql::{Context, Enum, ID, InputObject, Result, SimpleObject, Union};
use household_application::mcp_grants::{
    GrantedScopes, McpClientCandidate, McpGrant, McpGrantAdminPort, McpGrantError,
};
use uuid::Uuid;

use crate::{MutationErrorCode, actor, decode_household_id, internal_error};

pub type McpGrantAdmin = Option<Arc<dyn McpGrantAdminPort>>;

#[derive(Clone, Copy, Debug, Enum, Eq, PartialEq)]
pub enum McpGrantScope {
    Read,
    WritePending,
    WriteDocument,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct McpGrantObject {
    id: ID,
    owner_member_id: ID,
    client_id: String,
    scopes: Vec<McpGrantScope>,
    granted_at: crate::DateTime,
}

impl From<McpGrant> for McpGrantObject {
    fn from(grant: McpGrant) -> Self {
        let scopes = [
            (McpGrantScope::Read, grant.scopes.read),
            (McpGrantScope::WritePending, grant.scopes.write_pending),
            (McpGrantScope::WriteDocument, grant.scopes.write_document),
        ]
        .into_iter()
        .filter_map(|(scope, enabled)| enabled.then_some(scope))
        .collect();
        Self {
            id: grant.id.to_string().into(),
            owner_member_id: grant.owner_member_id.to_string().into(),
            client_id: grant.client_id,
            scopes,
            granted_at: grant.granted_at.into(),
        }
    }
}

#[derive(SimpleObject)]
#[graphql(name = "McpClientCandidate")]
pub struct McpClientCandidateObject {
    client_id: String,
    last_seen_at: crate::DateTime,
}

impl From<McpClientCandidate> for McpClientCandidateObject {
    fn from(candidate: McpClientCandidate) -> Self {
        Self {
            client_id: candidate.client_id,
            last_seen_at: candidate.last_seen_at.into(),
        }
    }
}

#[derive(InputObject)]
pub struct SetMcpGrantInput {
    household_id: ID,
    client_id: String,
    scopes: Vec<McpGrantScope>,
}

#[derive(InputObject)]
pub struct RevokeMcpGrantInput {
    household_id: ID,
    grant_id: ID,
}

#[derive(SimpleObject)]
pub struct McpGrantUserError {
    pub code: MutationErrorCode,
    pub message: String,
}

impl McpGrantUserError {
    fn new(code: MutationErrorCode) -> Self {
        Self {
            code,
            message: match code {
                MutationErrorCode::BadInput => {
                    "OAuthクライアントと許可する操作を指定してください。"
                }
                MutationErrorCode::NotFound => "対象の世帯またはOAuth許可が見つかりません。",
                MutationErrorCode::Conflict => "OAuth許可が変更されました。",
            }
            .to_owned(),
        }
    }
}

#[derive(SimpleObject)]
pub struct SetMcpGrantSuccess {
    grant: McpGrantObject,
}

#[derive(SimpleObject)]
pub struct RevokeMcpGrantSuccess {
    grant_id: ID,
}

#[derive(Union)]
pub enum SetMcpGrantResult {
    Success(SetMcpGrantSuccess),
    UserError(McpGrantUserError),
}

#[derive(Union)]
pub enum RevokeMcpGrantResult {
    Success(RevokeMcpGrantSuccess),
    UserError(McpGrantUserError),
}

pub async fn list(ctx: &Context<'_>, household_id: ID) -> Result<Option<Vec<McpGrantObject>>> {
    let actor = actor(ctx)?;
    let household_id = decode_household_id(&household_id)?;
    let Some(admin) = ctx.data::<McpGrantAdmin>()? else {
        return Ok(None);
    };
    match admin.list(actor.0, household_id).await {
        Ok(rows) => Ok(Some(rows.into_iter().map(Into::into).collect())),
        Err(McpGrantError::BadInput | McpGrantError::NotFound) => Ok(None),
        Err(error) => Err(internal_error(error)),
    }
}

pub async fn list_candidates(
    ctx: &Context<'_>,
    household_id: ID,
) -> Result<Option<Vec<McpClientCandidateObject>>> {
    let actor = actor(ctx)?;
    let household_id = decode_household_id(&household_id)?;
    let Some(admin) = ctx.data::<McpGrantAdmin>()? else {
        return Ok(None);
    };
    match admin.list_candidates(actor.0, household_id).await {
        Ok(rows) => Ok(Some(rows.into_iter().map(Into::into).collect())),
        Err(McpGrantError::BadInput | McpGrantError::NotFound) => Ok(None),
        Err(error) => Err(internal_error(error)),
    }
}

pub async fn set(ctx: &Context<'_>, input: SetMcpGrantInput) -> Result<SetMcpGrantResult> {
    let actor = actor(ctx)?;
    let Ok(household_id) = decode_household_id(&input.household_id) else {
        return Ok(SetMcpGrantResult::UserError(McpGrantUserError::new(
            MutationErrorCode::BadInput,
        )));
    };
    let Some(admin) = ctx.data::<McpGrantAdmin>()? else {
        return Ok(SetMcpGrantResult::UserError(McpGrantUserError::new(
            MutationErrorCode::NotFound,
        )));
    };
    let mut scopes = GrantedScopes::default();
    for scope in input.scopes {
        match scope {
            McpGrantScope::Read => scopes.read = true,
            McpGrantScope::WritePending => scopes.write_pending = true,
            McpGrantScope::WriteDocument => scopes.write_document = true,
        }
    }
    match admin
        .set(actor.0, household_id, &input.client_id, scopes)
        .await
    {
        Ok(grant) => Ok(SetMcpGrantResult::Success(SetMcpGrantSuccess {
            grant: grant.into(),
        })),
        Err(error) => grant_error(error).map(SetMcpGrantResult::UserError),
    }
}

pub async fn revoke(ctx: &Context<'_>, input: RevokeMcpGrantInput) -> Result<RevokeMcpGrantResult> {
    let actor = actor(ctx)?;
    let (Ok(household_id), Ok(grant_id)) = (
        decode_household_id(&input.household_id),
        Uuid::parse_str(input.grant_id.as_str()),
    ) else {
        return Ok(RevokeMcpGrantResult::UserError(McpGrantUserError::new(
            MutationErrorCode::BadInput,
        )));
    };
    let Some(admin) = ctx.data::<McpGrantAdmin>()? else {
        return Ok(RevokeMcpGrantResult::UserError(McpGrantUserError::new(
            MutationErrorCode::NotFound,
        )));
    };
    match admin.revoke(actor.0, household_id, grant_id).await {
        Ok(()) => Ok(RevokeMcpGrantResult::Success(RevokeMcpGrantSuccess {
            grant_id: input.grant_id,
        })),
        Err(error) => grant_error(error).map(RevokeMcpGrantResult::UserError),
    }
}

fn grant_error(error: McpGrantError) -> Result<McpGrantUserError> {
    match error {
        McpGrantError::BadInput => Ok(McpGrantUserError::new(MutationErrorCode::BadInput)),
        McpGrantError::NotFound => Ok(McpGrantUserError::new(MutationErrorCode::NotFound)),
        error => Err(internal_error(error)),
    }
}
