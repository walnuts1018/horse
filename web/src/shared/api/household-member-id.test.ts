import { describe, expect, it } from "vitest";

import { householdMemberId } from "./household-member-id";

describe("householdMemberId", () => {
  const authMemberId = "00000000-0000-0000-0000-000000000e2e";
  const relayMemberId = "TWVtYmVyOgAAAAAAAAAAAAAAAAAADi4";

  it("encodes the auth UUID as a GraphQL Member ID", () => {
    expect(householdMemberId(authMemberId)).toBe(relayMemberId);
  });

  it("preserves an already encoded GraphQL Member ID", () => {
    expect(householdMemberId(relayMemberId)).toBe(relayMemberId);
  });
});
