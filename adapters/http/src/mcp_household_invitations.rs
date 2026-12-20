use std::sync::Arc;

use chrono::{Duration, Utc};
use horse_graphql_api::{
    Schema, encode_household_id,
    node_id::{NodeKind, encode},
};
use rmcp::{
    ErrorData,
    model::{CallToolResult, MetaObject, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use url::Url;
use uuid::Uuid;

use super::{
    HouseholdContext,
    management_tools::{checked_id, find_household, run_graphql, union_result},
};

#[derive(Clone, Copy)]
pub(super) enum InvitationTool {
    List,
    Create,
    Revoke,
}

impl InvitationTool {
    pub(super) const ALL: [Self; 3] = [Self::List, Self::Create, Self::Revoke];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::List => "list_household_invitations",
            Self::Create => "create_household_invitation",
            Self::Revoke => "revoke_household_invitation",
        }
    }

    pub(super) fn tool(self) -> Tool {
        let id = json!({"type":"string","format":"uuid"});
        let (description, required, properties) = match self {
            Self::List => (
                "List an owned household's current and historical invitation statuses. Returns IDs and dates, not invitation links or credentials.",
                json!(["household_id"]),
                json!({
                    "household_id": id,
                    "limit": {"type":"integer","minimum":1,"maximum":100,"default":50},
                    "cursor": {"type":"string","minLength":1,"maxLength":2048},
                }),
            ),
            Self::Create => (
                "Create a new private invite link for a household owner. Confirm the intended household and expiration first. This does not send the link or change any existing link's expiration. Return the link only to the authenticated owner and do not send it to anyone. If the response is lost, list invitations before creating another.",
                json!(["household_id"]),
                json!({
                    "household_id": id,
                    "expires_in_days": {"type":"integer","enum":[1,7,30],"default":7},
                }),
            ),
            Self::Revoke => (
                "Revoke one pending invitation link for a household owner. Show the exact link record from list_household_invitations and require the owner's explicit approval in the MCP client. This does not remove any member or revoke any other invitation.",
                json!(["household_id", "invitation_id"]),
                json!({
                    "household_id": id,
                    "invitation_id": {"type":"string","minLength":1,"maxLength":100},
                }),
            ),
        };
        Tool::new(
            self.name(),
            description,
            Arc::new(Map::from_iter([
                ("type".into(), json!("object")),
                ("required".into(), required),
                ("additionalProperties".into(), json!(false)),
                ("properties".into(), properties),
            ])),
        )
        .with_annotations(
            ToolAnnotations::new()
                .read_only(matches!(self, Self::List))
                .destructive(matches!(self, Self::Revoke))
                .idempotent(matches!(self, Self::List))
                .open_world(false),
        )
        .with_meta(MetaObject(Map::from_iter([(
            "securitySchemes".into(),
            json!([{"type":"oauth2","scopes":[]}]),
        )])))
    }

    pub(super) async fn execute(
        self,
        schema: &Schema,
        origin: &Url,
        households: &[HouseholdContext],
        args: Option<Map<String, Value>>,
    ) -> Result<CallToolResult, ErrorData> {
        let args = Value::Object(args.unwrap_or_default());
        let output = match self {
            Self::List => {
                let input: ListInput = serde_json::from_value(args).map_err(|_| invalid_input())?;
                let household = find_household(households, input.household_id)?;
                let limit = input.limit.unwrap_or(50);
                if !(1..=100).contains(&limit)
                    || input
                        .cursor
                        .as_ref()
                        .is_some_and(|cursor| cursor.is_empty() || cursor.len() > 2048)
                {
                    return Err(invalid_input());
                }
                let result = run_graphql(
                    schema,
                    household,
                    LIST,
                    json!({
                        "householdId": encode_household_id(input.household_id).as_str(),
                        "first": limit,
                        "after": input.cursor,
                    }),
                    "result",
                )
                .await?;
                let invitations: Vec<_> = result["edges"]
                    .as_array()
                    .ok_or_else(invalid_input)?
                    .iter()
                    .map(|edge| invitation(&edge["node"], input.household_id))
                    .collect::<Result<_, _>>()?;
                let has_next = result["pageInfo"]["hasNextPage"].as_bool().unwrap_or(false);
                json!({
                    "invitations": invitations,
                    "total_count": result["totalCount"],
                    "next_cursor": if has_next { result["pageInfo"]["endCursor"].clone() } else { Value::Null },
                })
            }
            Self::Create => {
                let input: CreateInput =
                    serde_json::from_value(args).map_err(|_| invalid_input())?;
                let household = find_household(households, input.household_id)?;
                let days = input.expires_in_days.unwrap_or(7);
                if !matches!(days, 1 | 7 | 30) {
                    return Err(ErrorData::invalid_params(
                        "Choose a validity of 1, 7, or 30 days.",
                        None,
                    ));
                }
                let expires_at = (Utc::now() + Duration::days(i64::from(days))).to_rfc3339();
                let mut url = origin.join("/").map_err(|_| {
                    ErrorData::internal_error("Household URL is unavailable.", None)
                })?;
                let operation = run_graphql(
                    schema,
                    household,
                    CREATE,
                    json!({"input": {
                        "householdId": encode_household_id(input.household_id).as_str(),
                        "expiresAt": expires_at,
                    }}),
                    "result",
                )
                .await?;
                let result = union_result(operation)?;
                let token = result["result"]["token"].as_str().ok_or_else(|| {
                    ErrorData::internal_error("Invitation link is unavailable.", None)
                })?;
                let fragment = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("invite", token)
                    .finish();
                url.set_fragment(Some(&fragment));
                json!({
                    "invitation": invitation(&result["result"]["invitation"], input.household_id)?,
                    "invitation_url": url.as_str(),
                })
            }
            Self::Revoke => {
                let input: RevokeInput =
                    serde_json::from_value(args).map_err(|_| invalid_input())?;
                let household = find_household(households, input.household_id)?;
                let invitation_id =
                    checked_id(&input.invitation_id, NodeKind::HouseholdInvitation)?;
                let operation = run_graphql(
                    schema,
                    household,
                    REVOKE,
                    json!({"input": {
                        "householdId": encode_household_id(input.household_id).as_str(),
                        "invitationId": encode(NodeKind::HouseholdInvitation, invitation_id).as_str(),
                    }}),
                    "result",
                )
                .await?;
                let result = union_result(operation)?;
                json!({"invitation": invitation(&result["result"], input.household_id)?})
            }
        };
        Ok(CallToolResult::structured(output))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListInput {
    household_id: Uuid,
    limit: Option<i32>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateInput {
    household_id: Uuid,
    expires_in_days: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeInput {
    household_id: Uuid,
    invitation_id: String,
}

fn invalid_input() -> ErrorData {
    ErrorData::invalid_params(
        "Check the invitation tool's household, identifiers and options.",
        None,
    )
}

fn invitation(record: &Value, household_id: Uuid) -> Result<Value, ErrorData> {
    let status = match record["__typename"].as_str() {
        Some("PendingHouseholdInvitation") => "pending",
        Some("AcceptedHouseholdInvitation") => "accepted",
        Some("RevokedHouseholdInvitation") => "revoked",
        Some("ExpiredHouseholdInvitation") => "expired",
        _ => {
            return Err(ErrorData::internal_error(
                "Invitation status is unavailable.",
                None,
            ));
        }
    };
    Ok(json!({
        "household_id": household_id,
        "invitation_id": record["id"],
        "status": status,
        "created_at": record["createdAt"],
        "expires_at": record["expiresAt"],
        "accepted_at": record["acceptedAt"],
        "revoked_at": record["revokedAt"],
    }))
}

const LIST: &str = "query($householdId:ID!,$first:Int!,$after:String) {
  result:householdInvitations(householdId:$householdId,first:$first,after:$after) {
    edges { node {
      __typename id createdAt expiresAt
      ... on AcceptedHouseholdInvitation { acceptedAt }
      ... on RevokedHouseholdInvitation { revokedAt }
    }}
    totalCount pageInfo { hasNextPage endCursor }
  }
}";
const CREATE: &str = "mutation($input:CreateHouseholdInvitationInput!) {
  result:createHouseholdInvitation(input:$input) {
    __typename
    ... on CreateHouseholdInvitationSuccess {
      result { token invitation { __typename id createdAt expiresAt } }
    }
    ... on MutationError { code }
  }
}";
const REVOKE: &str = "mutation($input:RevokeHouseholdInvitationInput!) {
  result:revokeHouseholdInvitation(input:$input) {
    __typename
    ... on RevokeHouseholdInvitationSuccess {
      result {
        __typename id createdAt expiresAt
        ... on RevokedHouseholdInvitation { revokedAt }
      }
    }
    ... on MutationError { code }
  }
}";

#[cfg(test)]
#[path = "mcp_household_invitations_db_test.rs"]
mod tests;
