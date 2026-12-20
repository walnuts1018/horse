import { canonicalRelayId } from "./relay-id";

export function householdMemberId(memberId: string) {
  return canonicalRelayId("Member", memberId);
}
