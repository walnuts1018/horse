import { expect, it } from "vitest";

import type { PurchaseItem } from "../../../shared/api";

import { correctionChanges, initialCorrectionBaseline } from "./recorded-purchase-correction";

const members = [{ id: "a" }, { id: "b" }];
const item = (weight: number): PurchaseItem => ({
  id: String(weight),
  name: "合成品目",
  amountYen: 100,
  remainingRefundableAmountYen: 100,
  revision: 1,
  allocations: [],
  tags: [],
  memberAllocations: [{ memberId: weight === 100 ? "a" : "b", weight, amountYen: 100 }],
});

it("記録済みの支払元と100対0を保ち、変更した項目だけを送る", () => {
  const original = initialCorrectionBaseline(
    { payer: { kind: "SHARED" }, totalYen: 100, items: [item(100)] },
    members,
  );
  expect(original.weights).toEqual([{ memberId: "a", weight: 100 }]);
  const unchanged = { amount: "100", payer: "shared", weights: { a: "50", b: "0" } };
  expect(correctionChanges(original, unchanged).changes).toBeNull();
  expect(correctionChanges(original, { ...unchanged, amount: "200" }).changes).toEqual({
    replacementTotalYen: 200,
  });
  expect(correctionChanges(original, { ...unchanged, payer: "member:b" }).changes).toEqual({
    replacementTotalYen: 100,
    payer: { kind: "MEMBER", memberId: "b" },
  });
  expect(correctionChanges(original, { ...unchanged, amount: "100" }).changes).toBeNull();
});

it("品目ごとの負担が違うときは実額を示し、代表の割合を送らない", () => {
  const original = initialCorrectionBaseline(
    { payer: { kind: "MEMBER", memberId: "a" }, totalYen: 200, items: [item(100), item(1)] },
    members,
  );
  expect(original.weights).toBeUndefined();
  expect(original.memberAmounts).toEqual([
    { memberId: "a", amountYen: 100 },
    { memberId: "b", amountYen: 100 },
  ]);
  const values = { amount: "200", payer: "member:a" };
  expect(correctionChanges(original, values).changes).toBeNull();
  expect(correctionChanges(original, { ...values, amount: "0", payer: "shared" }).changes).toEqual({
    replacementTotalYen: 0,
  });
  expect(
    correctionChanges({ ...original, totalYen: 0 }, { ...values, amount: "0", payer: "shared" })
      .changes,
  ).toBeNull();
});
