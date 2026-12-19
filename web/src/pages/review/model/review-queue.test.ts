import { expect, test } from "vitest";

import { pendingPurchasesByAmount } from "./review-queue";

const row = (id: string, totalYen: number, occurredAt: string) => ({
  id,
  totalYen,
  occurredAt,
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
  expect(pendingPurchasesByAmount(rows, new Set(["handled"])).map(({ id }) => id)).toEqual([
    "newer",
    "older",
    "small",
  ]);
});
