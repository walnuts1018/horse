import { describe, expect, it } from "vitest";

import { samePaymentAllocations } from "./payment-allocation-equivalence";

describe("samePaymentAllocations", () => {
  it("ignores the order of allocations", () => {
    expect(
      samePaymentAllocations(
        [
          { paymentAccountId: "a", amountYen: 100 },
          { paymentAccountId: "b", amountYen: 200 },
        ],
        [
          { paymentAccountId: "b", amountYen: 200 },
          { paymentAccountId: "a", amountYen: 100 },
        ],
      ),
    ).toBe(true);
  });

  it("treats split entries for the same account as their total", () => {
    expect(
      samePaymentAllocations(
        [{ paymentAccountId: "a", amountYen: 300 }],
        [
          { paymentAccountId: "a", amountYen: 100 },
          { paymentAccountId: "a", amountYen: 200 },
        ],
      ),
    ).toBe(true);
  });

  it("detects different amounts or accounts", () => {
    expect(
      samePaymentAllocations(
        [{ paymentAccountId: "a", amountYen: 100 }],
        [{ paymentAccountId: "a", amountYen: 101 }],
      ),
    ).toBe(false);
    expect(
      samePaymentAllocations(
        [{ paymentAccountId: "a", amountYen: 100 }],
        [{ paymentAccountId: "b", amountYen: 100 }],
      ),
    ).toBe(false);
  });
});
