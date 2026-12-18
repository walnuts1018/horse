import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { fn, userEvent } from "storybook/test";

import { LedgerPage, parseLedgerSearch, type LedgerSearch } from "../../src/pages/ledger";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql } from "./household-data";

const onAdd = fn();
const onUnsavedChanges = fn();

function LedgerStory({ initialFilters = {} }: { initialFilters?: Partial<LedgerSearch> }) {
  const [filters, setFilters] = useState(() => parseLedgerSearch(initialFilters));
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

const meta = {
  title: "画面/帳簿",
  component: LedgerStory,
  parameters: { layout: "fullscreen" },
  beforeEach: () => mockStoryApi({ graphql: householdGraphql }),
} satisfies Meta<typeof LedgerStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Purchases: Story = {};

export const Mobile: Story = {
  globals: { viewport: { value: "mobile", isRotated: false } },
};

export const NarrowFilters: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "絞り込み" }));
  },
};
