import { fetchQuery, graphql } from "react-relay";

import type { McpGrantsQuery } from "../../../shared/api/__generated__/McpGrantsQuery.graphql";
import type { RevokeMcpGrantMutation } from "../../../shared/api/__generated__/RevokeMcpGrantMutation.graphql";
import type { SetMcpGrantMutation } from "../../../shared/api/__generated__/SetMcpGrantMutation.graphql";

import { commitGraphQLMutation, getRelayEnvironment, MutationUserError } from "../../../shared/api";

const grantsQuery = graphql`
  query McpGrantsQuery($householdId: ID!) {
    mcpGrants(householdId: $householdId) {
      id
      ownerMemberId
      clientId
      scopes
    }
  }
`;

const setGrantMutation = graphql`
  mutation SetMcpGrantMutation($input: SetMcpGrantInput!) {
    setMcpGrant(input: $input) {
      __typename
      ... on SetMcpGrantSuccess {
        grant {
          id
          ownerMemberId
          clientId
          scopes
        }
      }
      ... on McpGrantUserError {
        code
        message
      }
    }
  }
`;

const revokeGrantMutation = graphql`
  mutation RevokeMcpGrantMutation($input: RevokeMcpGrantInput!) {
    revokeMcpGrant(input: $input) {
      __typename
      ... on RevokeMcpGrantSuccess {
        grantId
      }
      ... on McpGrantUserError {
        code
        message
      }
    }
  }
`;

export type McpGrant = NonNullable<McpGrantsQuery["response"]["mcpGrants"]>[number];
export type McpGrantInput = SetMcpGrantMutation["variables"]["input"];

export async function readMcpGrants(householdId: string) {
  const result = await fetchQuery<McpGrantsQuery>(
    getRelayEnvironment(),
    grantsQuery,
    { householdId },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!result) throw new Error("アプリ連携の許可を取得できませんでした。");
  return result.mcpGrants;
}

export function setMcpGrant(input: McpGrantInput) {
  return commitGraphQLMutation<SetMcpGrantMutation, McpGrant>(
    setGrantMutation,
    { input },
    ({ setMcpGrant: result }) => {
      if (result.__typename === "McpGrantUserError") {
        throw new MutationUserError(result.message, result.code);
      }
      if (result.__typename !== "SetMcpGrantSuccess") {
        throw new Error("アプリ連携の許可を保存できませんでした。");
      }
      return result.grant;
    },
  );
}

export function revokeMcpGrant(input: RevokeMcpGrantMutation["variables"]["input"]) {
  return commitGraphQLMutation<RevokeMcpGrantMutation, void>(
    revokeGrantMutation,
    { input },
    ({ revokeMcpGrant: result }) => {
      if (result.__typename === "McpGrantUserError") {
        throw new MutationUserError(result.message, result.code);
      }
      if (result.__typename !== "RevokeMcpGrantSuccess" || result.grantId !== input.grantId) {
        throw new Error("アプリ連携の許可を取り消せませんでした。");
      }
    },
  );
}
