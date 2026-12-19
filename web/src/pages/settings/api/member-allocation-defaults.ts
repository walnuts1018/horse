import { graphql } from "react-relay";
import { z } from "zod";

import {
  commitGraphQLMutation,
  assertGraphQLMutationSuccess,
  type SetMemberAllocationDefaultsMutation,
} from "../../../shared/api";

const setMemberAllocationDefaultsMutation = graphql`
  mutation SetMemberAllocationDefaultsMutation($input: SetMemberAllocationDefaultsInput!) {
    setMemberAllocationDefaults(input: $input) {
      __typename
      ... on SetMemberAllocationDefaultsSuccess {
        effectiveFrom
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export function setMemberAllocationDefaults(
  input: SetMemberAllocationDefaultsMutation["variables"]["input"],
) {
  return commitGraphQLMutation<SetMemberAllocationDefaultsMutation, void>(
    setMemberAllocationDefaultsMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.setMemberAllocationDefaults,
        "SetMemberAllocationDefaultsSuccess",
        "負担割合を保存できませんでした",
        "負担割合の保存結果を取得できませんでした",
      );
    },
  );
}

const scheduledRevision = z.object({
  effective_from: z.string(),
  version: z.string(),
});

type MemberWeight = { member_id: string; weight: number };
type ScheduleTarget = { original_date: string; expected_version: string };
type ScheduleValues = { effective_from: string; allocations: MemberWeight[] };
type ScheduleChange =
  | ({ action: "create" } & ScheduleValues)
  | ({ action: "revise" } & ScheduleTarget & ScheduleValues)
  | ({ action: "cancel" } & ScheduleTarget);

const endpoint = (householdId: string) =>
  "/purchases/member-allocation-schedule/" + encodeURIComponent(householdId);

export async function readScheduledAllocations(householdId: string) {
  const response = await fetch(endpoint(householdId));
  if (!response.ok) throw new Error("適用予定の負担割合を取得できませんでした。");
  return z.array(scheduledRevision).parse(await response.json());
}

export async function changeAllocationSchedule(householdId: string, change: ScheduleChange) {
  const response = await fetch(endpoint(householdId), {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(change),
  });
  if (response.status === 204) return;
  const result: unknown = await response.json().catch(() => null);
  const error = z.object({ message: z.string() }).safeParse(result);
  throw new Error(error.success ? error.data.message : "負担割合を保存できませんでした。");
}
