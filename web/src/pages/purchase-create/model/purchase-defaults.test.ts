import { describe, expect, it } from "vitest";

import { orderPaymentAccountsByUsage } from "./purchase-defaults";

describe("payment account order", () => {
  it("prioritizes frequently used payment accounts without changing tie order", () => {
    const accounts = [{ id: "account-1" }, { id: "account-2" }, { id: "account-3" }];
    const history = [
      { paymentAllocations: [{ paymentAccountId: "account-2" }] },
      {
        paymentAllocations: [{ paymentAccountId: "account-1" }, { paymentAccountId: "account-2" }],
      },
      {
        paymentAllocations: [{ paymentAccountId: "account-1" }, { paymentAccountId: "account-2" }],
      },
    ];

    expect(orderPaymentAccountsByUsage(accounts, history).map(({ id }) => id)).toEqual([
      "account-2",
      "account-1",
      "account-3",
    ]);
  });
});
