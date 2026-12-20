import { describe, expect, it } from "vitest";

import type { EditableCorrectionBaseline } from "../api/correct-recorded-purchase";

import { correctionDetailChanges } from "./detail-correction";

const recorded: EditableCorrectionBaseline = {
  merchant: "Shop",
  occurredAt: "2026-01-10T00:03:04.123456Z",
  datePrecision: "DATE_TIME",
  items: [
    {
      id: "a",
      name: "Tea",
      categoryId: null,
      amountYen: 100,
      memberAllocations: [{ memberId: "m", weight: 1, amountYen: 100 }],
    },
    {
      id: "b",
      name: "Bread",
      categoryId: "c",
      amountYen: 200,
      memberAllocations: [{ memberId: "n", weight: 1, amountYen: 200 }],
    },
  ],
};
const payer = { kind: "MEMBER", memberId: "m" } as const;

describe("recorded purchase detail correction", () => {
  it("emits only the changed item and ignores a proportional weight no-op", () => {
    expect(
      correctionDetailChanges(recorded, payer, {
        merchant: "Shop",
        items: { a: { name: "Tea", weights: { m: "2" } }, b: { amount: "220" } },
      }),
    ).toEqual({ patch: { items: [{ id: "b", amountYen: 220 }] } });
  });

  it("preserves recorded subsecond time when only the Tokyo date changes", () => {
    expect(correctionDetailChanges(recorded, payer, { day: "2026-01-12" })).toEqual({
      patch: { occurredAt: "2026-01-12T09:03:04.123456+09:00" },
    });
  });

  it("区別する: 時刻の解除と午前0時への訂正", () => {
    expect(correctionDetailChanges(recorded, payer, { time: "" })).toEqual({
      patch: { occurredOn: "2026-01-10" },
    });
    expect(
      correctionDetailChanges({ ...recorded, datePrecision: "DATE_ONLY" }, payer, {
        time: "00:00",
      }),
    ).toEqual({ patch: { occurredAt: "2026-01-10T00:00:00+09:00" } });
  });

  it("sends explicit all-item weights in place of individual weight changes, but keeps other changes", () => {
    expect(
      correctionDetailChanges(recorded, payer, {
        allWeights: { m: "1", n: "2" },
        items: { a: { weights: { m: "1", n: "5" }, name: "Hot tea" } },
      }),
    ).toEqual({
      patch: {
        allMemberAllocations: [
          { memberId: "m", weight: 1 },
          { memberId: "n", weight: 2 },
        ],
        items: [{ id: "a", name: "Hot tea" }],
      },
    });
  });
});
