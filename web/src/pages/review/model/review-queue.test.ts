import { expect, test } from "vitest";

import { pendingPurchasesByAmount } from "./review-queue";

const row = (id: string, totalYen: number, occurredAt: string) => ({
  id,
  totalYen,
  occurredAt,
  revision: 1,
  reviewStatus: "PENDING" as const,
});

test("金額と日付で未確認の取引を並べ、処理済みの取引は除く", () => {
  const rows = [
    row("small", 99, "2026-12-01"),
    row("older", 300, "2026-12-01"),
    row("newer", 300, "2026-12-02"),
    row("handled", 800, "2026-12-03"),
    { ...row("confirmed", 700, "2026-12-03"), reviewStatus: "CONFIRMED" as const },
  ];
  expect(pendingPurchasesByAmount(rows, new Map([["handled", 1]])).map(({ id }) => id)).toEqual([
    "newer",
    "older",
    "small",
  ]);
});

test("別の端末で未確認に戻した版を表示し、処理済みの版以前は除く", () => {
  const purchase = row("handled", 800, "2026-12-03");
  const handled = new Map([[purchase.id, 2]]);
  expect(pendingPurchasesByAmount([purchase, { ...purchase, revision: 2 }], handled)).toEqual([]);
  const reopened = { ...purchase, revision: 4 };
  expect(pendingPurchasesByAmount([reopened], handled)).toEqual([reopened]);
});
