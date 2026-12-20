use std::sync::Arc;

use horse_graphql_api::node_id::{NodeKind, encode};
use horse_postgres_common::PgPool;
use household_application::membership::{MembershipError, MembershipOperation};
use household_postgres::{
    household_membership::HouseholdMembershipError,
    mcp_membership_changes::{self, Approval, Error, Request},
};
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{HouseholdContext, VerifiedMcpActor, file_credentials, management_tools};

#[derive(Clone, Copy)]
pub(super) enum MembershipTool {
    Preview,
    Apply,
}

impl MembershipTool {
    pub(super) const ALL: [Self; 2] = [Self::Preview, Self::Apply];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Preview => "preview_household_membership_change",
            Self::Apply => "apply_household_membership_change",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let mut properties = Map::from_iter([
            (
                "household_id".into(),
                json!({"type":"string","format":"uuid"}),
            ),
            (
                "action".into(),
                json!({"type":"string","enum":["leave","remove_member","transfer_ownership"]}),
            ),
            (
                "member_id".into(),
                json!({
                    "type":"string", "minLength":1, "maxLength":100,
                    "description":"Target member ID from get_household_context. Omit for leave."
                }),
            ),
        ]);
        let mut required = vec!["household_id", "action"];
        let (description, read_only) = match self {
            Self::Preview => (
                "Preview leaving a household yourself, removing an active member, or transferring your owner role to a member who can sign in. Uses the same permissions and protections as Horse Web. Existing financial history is retained.",
                true,
            ),
            Self::Apply => {
                properties.extend([
                    (
                        "preview_id".into(),
                        json!({"type":"string","pattern":"^[0-9a-f]{32}$"}),
                    ),
                    (
                        "expected_revision".into(),
                        json!({"type":"string","pattern":"^[1-9][0-9]{0,18}$"}),
                    ),
                    (
                        "summary".into(),
                        json!({"type":"string","minLength":1,"maxLength":4096}),
                    ),
                ]);
                required.extend(["preview_id", "expected_revision", "summary"]);
                (
                    "Requires explicit approval in the MCP client. Show the user the human-readable summary from preview_household_membership_change, then pass the returned execution_arguments unchanged. An expired or changed preview cannot be used. This does not delete a household or its financial history.",
                    false,
                )
            }
        };
        let schema = json!({
            "type":"object", "properties":properties,
            "required":required, "additionalProperties":false,
        });
        Tool::new(
            self.name(),
            description,
            Arc::new(
                schema
                    .as_object()
                    .expect("membership tool schema is an object")
                    .clone(),
            ),
        )
        .with_annotations(
            ToolAnnotations::new()
                .read_only(read_only)
                .destructive(!read_only)
                .idempotent(false)
                .open_world(false),
        )
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(),
            json!([{ "type": "oauth2", "scopes": [] }]),
        )])))
    }

    pub(super) async fn execute(
        self,
        pool: &PgPool,
        actor: &VerifiedMcpActor,
        households: &[HouseholdContext],
        arguments: Option<Map<String, Value>>,
    ) -> Result<CallToolResult, ErrorData> {
        let input: Input = serde_json::from_value(Value::Object(arguments.unwrap_or_default()))
            .map_err(|_| {
                invalid("Check household_id, action, member_id and any required preview arguments.")
            })?;
        let household = management_tools::find_household(households, input.household_id)?;
        let target = input
            .member_id
            .as_deref()
            .map(|value| management_tools::checked_id(value, NodeKind::Member))
            .transpose()?;
        let request = Request {
            household_id: input.household_id,
            actor_id: household.actor_id,
            actor_subject: &actor.0,
            operation: input.action.into(),
            target,
        };
        match self {
            Self::Preview => {
                if input.preview_id.is_some()
                    || input.summary.is_some()
                    || input.expected_revision.is_some()
                {
                    return Err(invalid(
                        "Do not pass execution arguments when requesting a preview.",
                    ));
                }
                let preview_id = file_credentials::issue();
                let digest = file_credentials::digest(&preview_id);
                let preview = mcp_membership_changes::preview(pool, request, &digest)
                    .await
                    .map_err(workflow_error)?;
                let mut apply = json!({
                    "household_id": input.household_id,
                    "action": input.action,
                    "preview_id": preview_id,
                    "expected_revision": preview.household_revision.to_string(),
                    "summary": preview.summary,
                });
                if target.is_some() {
                    apply["member_id"] =
                        json!(encode(NodeKind::Member, preview.member_id).to_string());
                }
                Ok(CallToolResult::structured(json!({
                    "household_id": input.household_id,
                    "household_name": preview.household_name,
                    "member_id": encode(NodeKind::Member, preview.member_id).to_string(),
                    "member_display_name": preview.display_name,
                    "action": input.action,
                    "summary": preview.summary,
                    "expires_at": preview.expires_at,
                    "execution_arguments": apply,
                })))
            }
            Self::Apply => {
                let (Some(preview_id), Some(summary), Some(revision)) =
                    (input.preview_id, input.summary, input.expected_revision)
                else {
                    return Err(invalid(
                        "Pass execution_arguments exactly as returned by the preview.",
                    ));
                };
                let expected_revision = revision
                    .parse::<i64>()
                    .ok()
                    .filter(|value| *value > 0 && value.to_string() == revision)
                    .ok_or_else(|| invalid("Copy expected_revision from the preview."))?;
                if preview_id.len() != 32
                    || !preview_id
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                    || summary.is_empty()
                    || summary.chars().count() > 4096
                {
                    return Err(invalid(
                        "Pass execution_arguments exactly as returned by the preview.",
                    ));
                }
                let digest = file_credentials::digest(&preview_id);
                let household_id = mcp_membership_changes::apply(
                    pool,
                    request,
                    Approval {
                        preview_digest: &digest,
                        summary: &summary,
                        expected_revision,
                    },
                )
                .await
                .map_err(workflow_error)?;
                Ok(CallToolResult::structured(json!({
                    "household_id": household_id,
                    "action": input.action,
                    "member_id": encode(NodeKind::Member, target.unwrap_or(household.actor_id)).to_string(),
                    "applied": true,
                })))
            }
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Leave,
    RemoveMember,
    TransferOwnership,
}

impl From<Action> for MembershipOperation {
    fn from(action: Action) -> Self {
        match action {
            Action::Leave => Self::Leave,
            Action::RemoveMember => Self::Remove,
            Action::TransferOwnership => Self::TransferOwner,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    household_id: Uuid,
    action: Action,
    member_id: Option<String>,
    preview_id: Option<String>,
    summary: Option<String>,
    expected_revision: Option<String>,
}

fn workflow_error(error: Error) -> ErrorData {
    match error {
        Error::InvalidTarget => invalid(
            "Omit member_id when leaving. For removal or ownership transfer, select a different active member from get_household_context.",
        ),
        Error::StalePreview => ErrorData::invalid_params(
            "The preview expired, was already used, or no longer matches the household. Request a new preview and confirm it again.",
            Some(json!({"code":"MEMBERSHIP_PREVIEW_CHANGED"})),
        ),
        Error::TooManyPreviews => invalid("Too many active previews. Wait for one to expire."),
        Error::TargetNotLinked => {
            invalid("The new owner must join the household with a linked sign-in account first.")
        }
        Error::Workflow(MembershipError::LastOwner) => {
            invalid("Transfer ownership to a member who can sign in before the last owner leaves.")
        }
        Error::Workflow(MembershipError::ReferencedMember) => invalid(
            "An active shared-account funding rule or schedule still refers to this member. Update those settings before they leave or are removed.",
        ),
        Error::Workflow(_)
        | Error::Persistence(
            HouseholdMembershipError::HouseholdNotFound | HouseholdMembershipError::MemberNotFound,
        ) => invalid("You do not have permission to make this membership change."),
        other => {
            tracing::error!(?other, "Could not change household membership");
            ErrorData::internal_error("Could not change household membership.", None)
        }
    }
}

fn invalid(message: &'static str) -> ErrorData {
    ErrorData::invalid_params(message, None)
}
