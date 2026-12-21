import { describe, expect, it } from "vitest";

import { parseSettlementYen, settlementFundingDue } from "./settlement-view";

describe("settlementFundingDue", () => {
  it("sums required deposits without canceling credits", () => {
    expect(settlementFundingDue([{ amountDueYen: 5_000 }, { amountDueYen: -5_000 }])).toBe(5_000);
  });

  it("returns zero when all balances are credits or settled", () => {
    expect(settlementFundingDue([{ amountDueYen: -500 }, { amountDueYen: 0 }])).toBe(0);
  });
});

describe("parseSettlementYen", () => {
  it.each(["1250", "１２５０", "￥１，２５０円", "¥1,250", "1,250円"])(
    "accepts a whole yen amount copied as %s",
    (amount) => expect(parseSettlementYen(amount)).toBe(1250),
  );

  it.each(["1.5", "-100", "1e3", "1,20", "1 250", "￥1,20", "", "0", "1000000000001"])(
    "rejects %s without turning it into another amount",
    (amount) => expect(parseSettlementYen(amount)).toBeNull(),
  );
});
