import { fetchQuery, graphql } from "react-relay";

import {
  commitGraphQLMutation,
  getRelayEnvironment,
  type McpReviewPermissionsMutation,
  type McpReviewPermissionsQuery,
} from "../../../shared/api";

const query = graphql`
  query McpReviewPermissionsQuery($householdId: ID!) {
    mcpPurchaseReviewPermissions(householdId: $householdId)
  }
`;

const mutation = graphql`
  mutation McpReviewPermissionsMutation($householdId: ID!, $memberId: ID!, $enabled: Boolean!) {
    setMcpPurchaseReviewPermission(
      householdId: $householdId
      memberId: $memberId
      enabled: $enabled
    )
  }
`;

export async function readMcpReviewPermissions(householdId: string) {
  const data = await fetchQuery<McpReviewPermissionsQuery>(
    getRelayEnvironment(),
    query,
    { householdId },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!data) throw new Error("確認権限を読み込めませんでした。");
  return data.mcpPurchaseReviewPermissions;
}

export function setMcpReviewPermission(variables: McpReviewPermissionsMutation["variables"]) {
  return commitGraphQLMutation<McpReviewPermissionsMutation, boolean>(
    mutation,
    variables,
    (data) => data.setMcpPurchaseReviewPermission,
  );
}
