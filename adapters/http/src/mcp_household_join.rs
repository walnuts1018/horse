use std::sync::Arc;

use horse_graphql_api::{encode_household_id, household_lifecycle::invitation_token_digest};
use horse_postgres_common::PgPool;
use household_application::invitation::InvitationError;
use household_postgres::household_invitation::{
    HouseholdInvitationError, McpInvitationError, accept_mcp_invitation, preview_mcp_invitation,
};
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use url::Url;
use uuid::Uuid;

use super::VerifiedMcpActor;

#[derive(Clone, Copy)]
pub(super) enum JoinTool {
    Preview,
    Accept,
}

impl JoinTool {
    pub(super) const ALL: [Self; 2] = [Self::Preview, Self::Accept];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Preview => "preview_household_invitation",
            Self::Accept => "accept_household_invitation",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let mut properties = Map::from_iter([(
            "invitation_url".into(),
            json!({"type":"string","format":"uri","maxLength":2048}),
        )]);
        let mut required = vec!["invitation_url"];
        let description = match self {
            Self::Preview => {
                "Read the household name and expiry from a valid Horse invitation link supplied by the signed-in user. This does not join the household or consume the link."
            }
            Self::Accept => {
                properties.insert(
                    "household_id".into(),
                    json!({"type":"string","format":"uuid"}),
                );
                properties.insert(
                    "household_name".into(),
                    json!({"type":"string","minLength":1,"maxLength":120}),
                );
                required.extend(["household_id", "household_name"]);
                "Join one household as the signed-in user. First show the name and expiry from preview_household_invitation and get explicit user approval in the MCP client. Use the original invite link and copy the preview's household_id and household_name. This consumes the invitation, cannot join on another person's behalf, and never sends the link to anyone."
            }
        };
        Tool::new(
            self.name(),
            description,
            Arc::new(Map::from_iter([
                ("type".into(), json!("object")),
                ("required".into(), json!(required)),
                ("additionalProperties".into(), json!(false)),
                ("properties".into(), json!(properties)),
            ])),
        )
        .with_annotations(
            ToolAnnotations::new()
                .read_only(matches!(self, Self::Preview))
                .destructive(matches!(self, Self::Accept))
                .idempotent(matches!(self, Self::Preview))
                .open_world(false),
        )
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(),
            json!([{"type":"oauth2","scopes":[]}]),
        )])))
    }

    pub(super) async fn execute(
        self,
        pool: &PgPool,
        origin: &Url,
        actor: &VerifiedMcpActor,
        args: Option<Map<String, Value>>,
    ) -> Result<CallToolResult, ErrorData> {
        let args = Value::Object(args.unwrap_or_default());
        let result = match self {
            Self::Preview => {
                let input: PreviewInput = serde_json::from_value(args).map_err(|_| invalid())?;
                let digest =
                    digest_invite_url(origin, &input.invitation_url).ok_or_else(invalid)?;
                let preview = preview_mcp_invitation(pool, &actor.0, digest)
                    .await
                    .map_err(|error| tool_error(origin, error))?;
                json!({
                    "household_id": preview.household_id,
                    "household_name": preview.household_name,
                    "expires_at": preview.expires_at,
                    "already_member": preview.already_member,
                })
            }
            Self::Accept => {
                let input: AcceptInput = serde_json::from_value(args).map_err(|_| invalid())?;
                let digest =
                    digest_invite_url(origin, &input.invitation_url).ok_or_else(invalid)?;
                if input.household_id.is_nil()
                    || !(1..=120).contains(&input.household_name.chars().count())
                {
                    return Err(invalid());
                }
                let app_id = encode_household_id(input.household_id);
                let app_url = origin
                    .join(&format!("/households/{}", app_id.as_str()))
                    .map_err(|_| {
                        ErrorData::internal_error("Household URL is not configured.", None)
                    })?;
                let household_id = accept_mcp_invitation(
                    pool,
                    &actor.0,
                    digest,
                    input.household_id,
                    &input.household_name,
                )
                .await
                .map_err(|error| tool_error(origin, error))?;
                json!({
                    "household_id": household_id,
                    "household_name": input.household_name,
                    "household_url": app_url.as_str(),
                    "joined": true,
                })
            }
        };
        Ok(CallToolResult::structured(result))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewInput {
    invitation_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptInput {
    invitation_url: String,
    household_id: Uuid,
    household_name: String,
}

fn digest_invite_url(origin: &Url, url: &str) -> Option<[u8; 32]> {
    if url.len() > 2048 {
        return None;
    }
    let url = Url::parse(url).ok()?;
    if url.origin() != origin.origin()
        || url.path() != "/"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
    {
        return None;
    }
    let mut parameters = url::form_urlencoded::parse(url.fragment()?.as_bytes());
    let (key, token) = parameters.next()?;
    if key != "invite" || parameters.next().is_some() {
        return None;
    }
    invitation_token_digest(&token)
}

fn invalid() -> ErrorData {
    ErrorData::invalid_params(
        "Use the original Horse invitation URL and, when joining, the household ID and name shown in its preview.",
        None,
    )
}

fn tool_error(origin: &Url, error: McpInvitationError) -> ErrorData {
    match error {
        McpInvitationError::LoginRequired => ErrorData::invalid_params(
            "Sign in to Horse Web once with the same ZITADEL account, then try again.",
            Some(json!({
                "code":"HORSE_LOGIN_REQUIRED",
                "login_url": origin.join("/auth/login").ok().as_ref().map(Url::as_str),
            })),
        ),
        McpInvitationError::Invitation(HouseholdInvitationError::Workflow(
            InvitationError::AlreadyMember,
        )) => ErrorData::invalid_params(
            "You are already a member of this household.",
            Some(json!({"code":"ALREADY_MEMBER"})),
        ),
        McpInvitationError::Invitation(HouseholdInvitationError::Conflict) => {
            ErrorData::invalid_params(
                "The invitation or household changed. Refresh the preview and confirm it before joining.",
                Some(json!({"code":"INVITATION_CHANGED"})),
            )
        }
        McpInvitationError::Invitation(
            HouseholdInvitationError::InvitationNotFound
            | HouseholdInvitationError::HouseholdNotFound
            | HouseholdInvitationError::Workflow(
                InvitationError::NotFound
                | InvitationError::Expired
                | InvitationError::Revoked
                | InvitationError::AlreadyAccepted,
            ),
        ) => ErrorData::invalid_params(
            "This invitation is no longer available or does not belong to the previewed household.",
            Some(json!({"code":"INVITATION_UNAVAILABLE"})),
        ),
        error => {
            tracing::error!(?error, "MCP invitation operation failed");
            ErrorData::internal_error("Invitation service is unavailable.", None)
        }
    }
}
