import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";

import type { Household } from "../../src/shared/api";

import { SpendingAnalysis, SpendingCharts } from "../../src/pages/analysis";
import { MerchantSpending } from "../../src/pages/analysis/ui/merchant-spending";
import { StorySurface } from "./fixtures";

const meta = { title: "画面/支出分析", component: SpendingAnalysis } satisfies Meta<
  typeof SpendingAnalysis
>;
export default meta;
type Story = StoryObj;

const householdId = "story-household";
const longName = "長いカテゴリ名でも明細の金額と割合を読み取れるか確認するためのカテゴリ";
const january = "2027-01";
const december = "2026-12";
const months = ["2026-08", "2026-09", "2026-10", "2026-11", december, january];
const rows = [
  {
    period: january,
    categoryId: "food",
    categoryName: "食費",
    amountYen: 5_400,
    expenseYen: 6_000,
    refundYen: 600,
  },
  {
    period: january,
    categoryId: "long",
    categoryName: longName,
    amountYen: 2_000,
    expenseYen: 2_000,
    refundYen: 0,
  },
  {
    period: january,
    categoryId: "zero",
    categoryName: "0円の品目",
    amountYen: 0,
    expenseYen: 0,
    refundYen: 0,
  },
  {
    period: december,
    categoryId: null,
    categoryName: null,
    amountYen: -1_200,
    expenseYen: 0,
    refundYen: 1_200,
  },
];
const crowdedRows = [
  ...rows,
  ...Array.from({ length: 15 }, (_, index) => ({
    period: december,
    categoryId: `sample-${index}`,
    categoryName:
      index === 12 ? "個人のカテゴリ12" : index === 13 ? "共用のカテゴリ12" : `カテゴリ${index}`,
    amountYen: 100,
    expenseYen: 100,
    refundYen: 0,
  })),
];
const categories: Household["categories"] = [
  { id: "personal", name: "個人", archived: false },
  { id: "shared", name: "共用", archived: false },
  { id: "sample-12", name: "個人のカテゴリ12", archived: false },
  { id: "sample-13", name: "共用のカテゴリ12", archived: false },
];
const pendingRows = [
  ...rows,
  {
    period: january,
    categoryId: null,
    categoryName: null,
    amountYen: 2_000,
    expenseYen: 2_000,
    refundYen: 0,
  },
];

function Screen({ crowded = false }: { crowded?: boolean }) {
  const [selection, setSelection] = useState({ month: january, includePending: false });
  return (
    <SpendingAnalysis {...selection} onSelection={setSelection}>
      <SpendingCharts
        {...selection}
        householdId={householdId}
        months={months}
        onSelection={setSelection}
        rows={crowded ? crowdedRows : selection.includePending ? pendingRows : rows}
        categories={categories}
        colors={crowded ? { food: 12 } : undefined}
        pendingWithoutItemsCount={selection.includePending && selection.month === january ? 1 : 0}
      />
      <MerchantSpending householdId={householdId} {...selection} />
    </SpendingAnalysis>
  );
}

export const Monthly: Story = {
  render: () => (
    <StorySurface>
      <Screen />
    </StorySurface>
  ),
};

export const CategoryDensity: Story = {
  render: () => (
    <StorySurface>
      <Screen crowded />
    </StorySurface>
  ),
};
