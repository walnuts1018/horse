import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { fn } from "storybook/test";

import { LedgerPage, parseLedgerSearch, type LedgerSearch } from "../../src/pages/ledger";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql } from "./household-data";

const onAdd = fn();
const onUnsavedChanges = fn();
const pageSize = 32;

function LedgerConnectionStory({
  viewMode = "purchases",
}: {
  viewMode?: LedgerSearch["viewMode"];
}) {
  const [filters, setFilters] = useState(() => parseLedgerSearch({ viewMode }));
  return (
    <StorySurface>
      <LedgerPage
        household={storyHousehold}
        filters={filters}
        onFiltersChange={(updates) => setFilters((previous) => ({ ...previous, ...updates }))}
        onAdd={onAdd}
        onUnsavedChanges={onUnsavedChanges}
      />
    </StorySurface>
  );
}

function mockLedgerPages(failFirstAttempt: boolean) {
  let attempts = 0;
  const purchases = (variables: Record<string, unknown>) => {
    const result = householdGraphql.PurchasesQuery(variables);
    const seed = result.purchases.edges[0];
    if (!seed) return result;
    const firstPage = !variables.after;
    if (!firstPage && ++attempts === 1 && failFirstAttempt) {
      throw new Error("ページを取得できませんでした");
    }
    const start = firstPage ? 1 : pageSize + 1;
    const edges = Array.from({ length: firstPage ? pageSize : 1 }, (_, offset) => {
      const number = start + offset;
      const id = `paged-purchase-${number}`;
      return {
        cursor: id,
        node: {
          ...seed.node,
          id,
          merchant: `店舗${number}`,
          items: seed.node.items.map((item) => ({
            ...item,
            id: `${id}-item`,
            name: `品目${number}`,
          })),
        },
      };
    });
    return {
      purchases: {
        ...result.purchases,
        totalCount: pageSize + 1,
        ...(variables.itemMode === true && { totalItemCount: pageSize + 1 }),
        edges: edges.map((edge) => ({
          ...edge,
          ...(variables.itemMode === true && { matchingItems: edge.node.items }),
        })),
        pageInfo: {
          startCursor: edges[0]?.cursor ?? null,
          endCursor: edges.at(-1)?.cursor ?? null,
          hasNextPage: firstPage,
          hasPreviousPage: !firstPage,
        },
      },
    };
  };
  return mockStoryApi({
    graphql: {
      ...householdGraphql,
      PurchasesQuery: purchases,
      PurchasePaginationQuery: purchases,
    },
  });
}

const meta = {
  title: "画面/帳簿のページング",
  component: LedgerConnectionStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof LedgerConnectionStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Purchases: Story = {
  beforeEach: () => mockLedgerPages(false),
};

export const Items: Story = {
  args: { viewMode: "items" },
  beforeEach: () => mockLedgerPages(true),
};
