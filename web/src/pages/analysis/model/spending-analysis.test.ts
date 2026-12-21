import { describe, expect, it } from "vitest";

import { categoryColorForId } from "../../../shared/api";
import {
  expenseShare,
  shiftSpendingMonth,
  spendingLedgerSearch,
  spendingMonth,
  spendingMonths,
  spendingSeries,
} from "./spending-analysis";

const row = (period: string, categoryId: string, expenseYen: number) => ({
  period,
  categoryId,
  categoryName: categoryId,
  amountYen: expenseYen,
  expenseYen,
  refundYen: 0,
});

describe("支出分析", () => {
  it("年をまたいで月を移動し、不正な月を受け付けない", () => {
    expect(shiftSpendingMonth("2026-12", 1)).toBe("2027-01");
    expect(spendingMonths("2027-01")).toEqual([
      "2026-08",
      "2026-09",
      "2026-10",
      "2026-11",
      "2026-12",
      "2027-01",
    ]);
    expect(shiftSpendingMonth("1000-01", -1)).toBeUndefined();
    expect(spendingMonth("2026-13")).toBeUndefined();
  });

  it("支出とマイナスを相殺せず、未分類と0円の品目も区別する", () => {
    const [empty, month] = spendingSeries(
      ["2026-11", "2026-12"],
      [
        {
          period: "2026-12",
          categoryId: null,
          categoryName: null,
          amountYen: 100,
          expenseYen: 150,
          refundYen: 50,
        },
        {
          period: "2026-12",
          categoryId: "zero",
          categoryName: "0円",
          amountYen: 0,
          expenseYen: 0,
          refundYen: 0,
        },
      ],
    );
    expect(empty?.categories).toEqual([]);
    expect(month).toMatchObject({ expenseYen: 150, refundYen: 50, amountYen: 100 });
    expect(month?.categories.map((category) => category.key)).toEqual(["__uncategorized", "zero"]);
    expect(expenseShare(1, 2500)).toBe("0.1%未満");
    expect(expenseShare(2499, 2500)).toBe("99.9%超");
    expect(expenseShare(2500, 2500)).toBe("100%");
    expect(expenseShare(0, 0)).toBe("—");
  });

  it("表示期間で金額順位が変わっても、カテゴリの色は変わらない", () => {
    const rows = [
      row("2026-10", "food", 100),
      row("2026-10", "rent", 5),
      row("2026-11", "food", 7),
      row("2026-11", "rent", 10),
    ];
    const colorFor = (period: string, id: string) =>
      spendingSeries([period], rows, { food: 12 })[0]?.categories.find(({ key }) => key === id)
        ?.color;
    expect(colorFor("2026-10", "food")).toBe(categoryColorForId("food", { food: 12 }));
    expect(colorFor("2026-11", "food")).toBe(categoryColorForId("food", { food: 12 }));
    expect(colorFor("2026-10", "rent")).toBe(colorFor("2026-11", "rent"));
  });

  it("帳簿へ集計の月・カテゴリ・確認状態を渡す", () => {
    expect(spendingLedgerSearch("2026-12", null, true)).toEqual({
      fromMonth: "2026-12",
      toMonth: "2026-12",
      categoryFilter: "__uncategorized",
      spendingScope: "INCLUDING_PENDING",
    });
  });
});
