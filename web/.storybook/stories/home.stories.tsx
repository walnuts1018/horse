import type { Meta, StoryObj } from "@storybook/react-vite";

import { fn } from "storybook/test";

import { HomePage } from "../../src/pages/home";
import { japanMonth } from "../../src/shared/lib";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql, pageConnection } from "./household-data";

const meta = {
  title: "画面/ホーム",
  component: HomePage,
  args: { household: storyHousehold, onNavigateToPurchase: fn() },
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <StorySurface>
        <Story />
      </StorySurface>
    ),
  ],
  beforeEach: () => mockStoryApi({ graphql: householdGraphql }),
} satisfies Meta<typeof HomePage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Overview: Story = {};

export const Mobile: Story = {
  args: {
    household: {
      ...storyHousehold,
      name: "家族みんなで使っている暮らしと旅行と日々の買い物を記録する家計簿",
    },
  },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasesQuery: (variables) => {
          const { purchases } = householdGraphql.PurchasesQuery(variables);
          const [first, ...rest] = purchases.edges;
          if (!first) return { purchases };
          const previousYear = Number(japanMonth(new Date()).slice(0, 4)) - 1;
          return {
            purchases: {
              ...purchases,
              edges: [
                {
                  ...first,
                  node: {
                    ...first.node,
                    merchant: "",
                    occurredAt: `${previousYear}-02-03T12:00:00+09:00`,
                  },
                },
                ...rest,
              ],
            },
          };
        },
        HomeDashboardQuery: ({ from }) => ({
          pendingPurchases: { totalCount: 1_000_000 },
          monthlyCategorySpending: [{ period: from, amountYen: -999_999_999_999 }],
        }),
      },
    }),
  globals: { viewport: { value: "mobile", isRotated: false } },
};

export const FirstPurchase: Story = {
  args: {
    household: {
      ...storyHousehold,
      id: "first-purchase-household",
      accounts: [],
      pools: [],
      defaultAllocation: [],
    },
  },
  globals: { viewport: { value: "narrow", isRotated: false } },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasesQuery: () => ({ purchases: { ...pageConnection([]), syncCursor: null } }),
        HomeDashboardQuery: () => ({
          pendingPurchases: { totalCount: 0 },
          monthlyCategorySpending: [],
          settlement: { __typename: "OpenSettlement", lines: [] },
        }),
        AccountBalancesQuery: () => ({ accountBalances: [] }),
      },
    }),
};
