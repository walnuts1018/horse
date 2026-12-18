import { describe, expect, it, vi } from "vitest";

import type { Household } from "../../../shared/api";

vi.mock("../../../shared/api", () => ({
  isSharedPool: (pool: { __typename: string }) =>
    pool.__typename === "SharedPool" || pool.__typename === "UnconfiguredSharedPool",
  makeIdempotencyKey: () => "idempotency-key",
}));
vi.mock("../../../shared/lib", () => ({ errorMessage: String, japanMonth: String }));
vi.mock("../api/settlement-mutations", () => ({ recordSettlementFunding: vi.fn() }));
vi.mock("./pending-ledger-mutations", () => ({
  clearFundingIntent: vi.fn(),
  getFundingAccountDefaults: vi.fn(),
  getFundingIntent: vi.fn(),
  saveFundingAccountDefaults: vi.fn(),
  saveFundingIntent: vi.fn(),
}));
vi.mock("./settlement-view", () => ({ formatSettlementYen: String }));

import { resolveFundingTarget } from "./settlement-funding";

const household = {
  pools: [
    {
      __typename: "SharedPool",
      id: "shared-1",
      name: "共用1",
      defaultShareWeight: 1,
      fundingShares: [],
      settlementPolicy: "BALANCE_TO_STANDARD",
      fundingRuleVersion: 1,
    },
    {
      __typename: "SharedPool",
      id: "shared-2",
      name: "共用2",
      defaultShareWeight: 1,
      fundingShares: [],
      settlementPolicy: "BALANCE_TO_STANDARD",
      fundingRuleVersion: 1,
    },
  ],
  accounts: [
    { id: "account-1", name: "口座1", kind: "BANK", poolId: "shared-1" },
    { id: "account-2", name: "口座2", kind: "BANK", poolId: "shared-2" },
    { id: "card-1", name: "カード1", kind: "CARD", poolId: "shared-1" },
    { id: "personal-account", name: "個人口座", kind: "BANK", poolId: "personal" },
  ],
} satisfies Pick<Household, "pools" | "accounts">;

describe("resolveFundingTarget", () => {
  it("uses the shared pool that owns the selected destination account", () => {
    expect(resolveFundingTarget(household, "account-2")).toEqual({
      poolId: "shared-2",
      destinationAccountId: "account-2",
    });
  });

  it("uses the only shared pool without guessing a destination account", () => {
    expect(resolveFundingTarget({ ...household, pools: household.pools.slice(0, 1) }, "")).toEqual({
      poolId: "shared-1",
      destinationAccountId: undefined,
    });
  });

  it("does not pick a pool when there are several or none", () => {
    expect(() => resolveFundingTarget(household, "")).toThrow("入金先を選んでください");
    expect(() => resolveFundingTarget({ ...household, pools: [] }, "")).toThrow();
  });

  it("rejects stale, non-shared and card accounts", () => {
    expect(() => resolveFundingTarget(household, "deleted-account")).toThrow();
    expect(() => resolveFundingTarget(household, "personal-account")).toThrow();
    expect(() => resolveFundingTarget(household, "card-1")).toThrow();
  });
});
