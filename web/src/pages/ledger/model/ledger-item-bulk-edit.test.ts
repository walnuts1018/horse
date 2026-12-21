import { describe, expect, it } from "vitest";

import { ledgerItemSelectionModes } from "./ledger-item-selection";

describe("ledgerItemSelectionModes", () => {
  it("確定済みの有効な品目を選べるが、未確認・締め済み・取消済み・会計全体の調整は選べない", () => {
    const confirmed = {
      payer: { kind: "SHARED" },
      status: "POSTED",
      reviewStatus: "CONFIRMED",
    } as const;
    const cancellation = {
      id: "adjustment",
      occurredAt: "2026-02-01T00:00:00Z",
      amountDeltaYen: -200,
      reason: "取消",
    };
    const modes = ledgerItemSelectionModes([
      { status: "OPEN", items: [{ id: "legacy" }] },
      {
        ...confirmed,
        items: [{ id: "recorded" }, { id: "cancelled" }],
        recordedAdjustments: [{ ...cancellation, cancelledItemId: "cancelled" }],
      },
      {
        ...confirmed,
        items: [{ id: "adjusted" }],
        recordedAdjustments: [cancellation],
      },
      { ...confirmed, status: "CLOSED", items: [{ id: "closed" }] },
      { ...confirmed, reviewStatus: "PENDING", items: [{ id: "pending" }] },
      { ...confirmed, payer: { kind: "UNKNOWN" }, items: [{ id: "unknown-payer" }] },
    ]);

    expect(modes).toEqual(
      new Map([
        ["legacy", "legacy"],
        ["recorded", "recorded"],
      ]),
    );
  });
});
