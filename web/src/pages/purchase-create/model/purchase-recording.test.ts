import { expect, it } from "vitest";

import { splitPurchaseMemberYen } from "./purchase-recording";

it("apportions signed yen and uses raw member identity to break remainder ties", () => {
  const a = "00000000-0000-0000-0000-000000000001";
  const b = "00000000-0000-0000-0000-000000000002";
  const weights = [
    { memberId: b, weight: 1 },
    { memberId: a, weight: 1 },
  ];
  expect([...splitPurchaseMemberYen(5, weights)]).toEqual([
    [a, 3],
    [b, 2],
  ]);
  expect([...splitPurchaseMemberYen(-5, weights)]).toEqual([
    [a, -3],
    [b, -2],
  ]);
});
