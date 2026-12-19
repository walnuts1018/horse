import { fetchQuery, graphql } from "react-relay";

import type { MemberAllocationDefaultsQuery } from "./__generated__/MemberAllocationDefaultsQuery.graphql";

import { getRelayEnvironment } from "./relay-environment";

const memberAllocationDefaultsQuery = graphql`
  query MemberAllocationDefaultsQuery($householdId: ID!, $asOf: Date!) {
    memberAllocationDefaults(householdId: $householdId, asOf: $asOf) {
      memberId
      weight
    }
  }
`;

export async function readMemberAllocationDefaults(householdId: string, asOf: string) {
  const result = await fetchQuery<MemberAllocationDefaultsQuery>(
    getRelayEnvironment(),
    memberAllocationDefaultsQuery,
    { householdId, asOf },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!result) throw new Error("負担割合を取得できませんでした");
  return result.memberAllocationDefaults;
}
