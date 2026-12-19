import { describe, expect, it } from "vitest";

import { mapHousehold } from "./map-household";

describe("mapHousehold", () => {
  it("preserves account cardLast4 and normalizes missing values to null", () => {
    const mapped = mapHousehold({
      id: "household-1",
      name: "家計簿",
      revision: 1,
      members: [{ id: "member-1", displayName: "A", loginLinked: true, role: "OWNER" }],
      pools: [
        {
          __typename: "SharedPool",
          id: "pool-1",
          name: "共有",
          defaultShareWeight: 1,
          fundingRuleVersion: 1,
          fundingShares: [],
          settlementPolicy: "BALANCE_TO_STANDARD",
        },
      ],
      accounts: [
        { id: "acc-1", name: "カード", kind: "CARD", cardLast4: "1234", poolId: "pool-1" },
        { id: "acc-2", name: "現金", kind: "CASH", cardLast4: null, poolId: "pool-1" },
      ],
      categories: [],
      defaultAllocation: [],
    });

    expect(mapped.accounts[0]?.cardLast4).toBe("1234");
    expect(mapped.accounts[1]?.cardLast4).toBeNull();
  });
});
