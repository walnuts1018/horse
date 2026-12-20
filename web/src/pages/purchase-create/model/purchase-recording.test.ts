import { expect, it } from "vitest";

import {
  previewPurchaseMemberWeights,
  splitPurchaseMemberYen,
  sumPurchaseMemberYen,
} from "./purchase-recording";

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

it("does not apply yen targets when independently rounded items cannot match them", () => {
  const targets = [
    { memberId: "a", yen: 1 },
    { memberId: "b", yen: 1 },
  ];
  expect(previewPurchaseMemberWeights([1, 1, 0], targets)).toMatchObject({
    exact: false,
    shares: new Map([
      ["a", 2],
      ["b", 0],
    ]),
  });
  expect(previewPurchaseMemberWeights([-1, -1], targets)).toMatchObject({
    exact: false,
    shares: new Map([
      ["a", -2],
      ["b", 0],
    ]),
  });
  expect(previewPurchaseMemberWeights([3, -1], targets)).toMatchObject({
    exact: true,
    shares: new Map([
      ["a", 1],
      ["b", 1],
    ]),
  });
  expect(previewPurchaseMemberWeights([1, -1], targets)).toBeUndefined();
  expect(
    previewPurchaseMemberWeights(
      [2_147_483_649],
      [
        { memberId: "a", yen: 2_147_483_648 },
        { memberId: "b", yen: 1 },
      ],
    ),
  ).toBeUndefined();
});

it("retains existing item overrides when summing charges and discounts", () => {
  const weights = ["a", "b", "c"].map((memberId) => ({ memberId, weight: 1 }));
  const discountedItem = [{ memberId: "b", weight: 1 }];
  const targets = weights.map(({ memberId }) => ({ memberId, yen: 1 }));
  expect(previewPurchaseMemberWeights([3, 0], targets)?.exact).toBe(true);
  expect(sumPurchaseMemberYen([3, -1, 0], weights, [undefined, discountedItem])).toEqual(
    new Map([
      ["a", 1],
      ["b", 0],
      ["c", 1],
    ]),
  );
});
