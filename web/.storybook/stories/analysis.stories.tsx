import type { Meta, StoryObj } from "@storybook/react-vite";

import { AnalysisPage } from "../../src/pages/analysis";
import { mockStoryApi, storyHousehold, storyViewerId, StorySurface } from "./fixtures";

type Variables = Record<string, unknown>;

const noNextPage = { endCursor: null, hasNextPage: false };
const milkItemId = "story-analysis-milk\0本";

function connection<T>(nodes: readonly T[]) {
  return {
    edges: nodes.map((node, index) => ({ node, cursor: String(index + 1) })),
    pageInfo: { ...noNextPage, endCursor: nodes.length ? String(nodes.length) : null },
    totalCount: nodes.length,
  };
}

function month(variables: Variables, field: "from" | "to") {
  const value = variables[field];
  return typeof value === "string" && /^\d{4}-\d{2}$/.test(value) ? value : "2026-12";
}

function analysisFixtures(populated: boolean, failFirstPriceRequest = false) {
  const dining = storyHousehold.categories[0] ?? { id: "food", name: "食費" };
  const essentials = storyHousehold.categories[1] ?? { id: "daily", name: "日用品" };
  const viewerName =
    storyHousehold.members.find(({ id }) => id === storyViewerId)?.displayName ?? "花";
  return mockStoryApi({
    graphql: {
      HouseholdLedgerQuery: () => ({
        ledger: connection(
          populated
            ? [
                {
                  __typename: "PurchaseLedgerEntry",
                  __isLedgerEntry: "PurchaseLedgerEntry",
                  id: "story-analysis-ledger",
                  occurredAt: new Date().toISOString(),
                  createdAt: new Date().toISOString(),
                  description: "駅前スーパー",
                  amountYen: 2680,
                  currency: "JPY",
                  purchase: { id: "story-analysis-purchase" },
                },
              ]
            : [],
        ),
      }),
      AnalysisDashboardQuery: (variables: Variables) => {
        const from = month(variables, "from");
        const to = month(variables, "to");
        const categorySpending = [
          { period: from, categoryId: dining.id, categoryName: dining.name, amountYen: 22_160 },
          { period: to, categoryId: dining.id, categoryName: dining.name, amountYen: 31_840 },
          {
            period: to,
            categoryId: essentials.id,
            categoryName: essentials.name,
            amountYen: 10_240,
          },
          {
            period: to,
            categoryId: essentials.id,
            categoryName: essentials.name,
            amountYen: -1280,
          },
        ];
        return {
          monthlyCategorySpending: populated ? categorySpending : [],
          monthlyMemberSpending: {
            items: populated
              ? [
                  {
                    period: to,
                    memberId: storyViewerId,
                    memberName: viewerName,
                    amountYen: 40_800,
                  },
                ]
              : [],
            hasUnattributedPurchases: false,
          },
          purchaseAnalytics: populated
            ? [
                {
                  dimension: "merchant",
                  dimensionId: "story-analysis-merchant",
                  name: "駅前スーパー",
                  period: to,
                  amountYen: 31_840,
                  count: 11,
                },
                {
                  dimension: "item",
                  dimensionId: milkItemId,
                  name: "牛乳",
                  period: to,
                  amountYen: 1080,
                  count: 4,
                },
                {
                  dimension: "account",
                  dimensionId: "story-analysis-card",
                  name: "共用カード",
                  period: to,
                  amountYen: 40_800,
                  count: 11,
                },
                {
                  dimension: "pool",
                  dimensionId: storyHousehold.pools[0]?.id ?? "story-analysis-pool",
                  name: storyHousehold.pools[0]?.name ?? "共同費",
                  period: to,
                  amountYen: 40_800,
                  count: 11,
                },
              ]
            : [],
          budgetPeriods: populated
            ? [
                {
                  period: to,
                  budgets: [
                    {
                      budgetId: "story-analysis-budget",
                      householdId: storyHousehold.id,
                      categoryId: dining.id,
                      name: "食費",
                      amountYen: 40_000,
                      actualYen: 31_840,
                      remainingYen: 8160,
                      startsOn: `${from}-01`,
                      endsOn: null,
                      archived: false,
                      revision: 1,
                    },
                  ],
                },
              ]
            : [],
          recurringExpenses: connection(
            populated
              ? [
                  {
                    __typename: "RecurringExpense",
                    id: "story-analysis-recurring",
                    householdId: storyHousehold.id,
                    name: "インターネット",
                    merchant: "光回線",
                    amountYen: 5280,
                    currency: "JPY",
                    categoryId: null,
                    paymentAccountId: storyHousehold.accounts[0]?.id ?? null,
                    cadence: "MONTHLY",
                    startsOn: "2024-01-01",
                    nextDueOn: `${to}-20`,
                    endsOn: null,
                    archived: false,
                    revision: 1,
                  },
                ]
              : [],
          ),
        };
      },
      AnalysisPurchasePriceObservationsQuery: (variables: Variables) => {
        if (failFirstPriceRequest) {
          failFirstPriceRequest = false;
          throw new Error("Storybook: price request failed");
        }
        return {
          purchasePriceObservations:
            populated && Array.isArray(variables.itemIds) && variables.itemIds.includes(milkItemId)
              ? [
                  {
                    itemId: milkItemId,
                    occurredAt: `${month(variables, "to")}-10T07:00:00Z`,
                    amountYen: 270,
                    remainingRefundableAmountYen: 270,
                    effectiveUnitPriceNumeratorYen: "270",
                    effectiveUnitPriceDenominator: "1",
                    printedUnitPriceYen: 270,
                    printedUnitPriceQuantityNumerator: "1",
                    printedUnitPriceQuantityDenominator: "1",
                    printedUnitPriceUnit: "本",
                  },
                ]
              : [],
        };
      },
      AnalysisEvidenceQuery: (variables: Variables) => {
        const occurredAt = `${month(variables, "to")}-10T07:00:00Z`;
        const observation = {
          __typename: "UnmatchedObservation",
          sourceKind: "CARD",
          merchant: "書店",
          reportedAmountYen: 0,
          orderId: "",
          transactionId: "story-analysis-transaction",
        };
        return {
          purchases: connection(
            populated
              ? [
                  {
                    __typename: "Purchase",
                    id: "story-analysis-purchase",
                    occurredAt,
                    merchant: "駅前スーパー",
                    totalYen: 2680,
                  },
                ]
              : [],
          ),
          unmatchedObservations: connection(
            populated
              ? [
                  {
                    ...observation,
                    id: "story-analysis-uncleared",
                    occurredAt: null,
                    occurredOn: occurredAt.slice(0, 10),
                  },
                ]
              : [],
          ),
          undatedUnmatchedObservations: connection(
            populated
              ? [
                  {
                    ...observation,
                    id: "story-analysis-undated",
                    merchant: "店舗不明",
                    reportedAmountYen: null,
                  },
                ]
              : [],
          ),
        };
      },
    },
  });
}

const meta = {
  title: "画面/支出内訳",
  component: AnalysisPage,
  args: { household: storyHousehold },
  decorators: [
    (Story) => (
      <StorySurface>
        <Story />
      </StorySurface>
    ),
  ],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AnalysisPage>;

export default meta;

type Story = StoryObj<typeof meta>;

export const WithActivity: Story = { beforeEach: () => analysisFixtures(true) };
export const PriceRetry: Story = { beforeEach: () => analysisFixtures(true, true) };
export const Empty: Story = {
  args: { household: { ...storyHousehold, id: "story-empty-analysis" } },
  beforeEach: () => analysisFixtures(false),
};
