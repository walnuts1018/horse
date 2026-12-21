import type { Meta, StoryObj } from "@storybook/react-vite";

import { useRef, useState } from "react";

import type { Household, Tag } from "../../../shared/api";

import {
  defaultLedgerFilters,
  defaultLedgerSearch,
  type LedgerSearch,
} from "../model/ledger-search";
import { LedgerFilters } from "./ledger-filters";

import "./ledger-page.css";

const household: Household = {
  id: "household-1",
  name: "わが家",
  revision: 1,
  members: [
    { id: "member-1", displayName: "花子", role: "OWNER" },
    { id: "member-2", displayName: "太郎", role: "MEMBER" },
  ],
  pools: [
    {
      __typename: "SharedPool",
      id: "pool-shared",
      name: "共通",
      defaultShareWeight: 100,
      fundingShares: [],
      settlementPolicy: "BALANCE_TO_STANDARD",
      fundingRuleVersion: 1,
    },
  ],
  accounts: [{ id: "account-card", name: "家族カード", kind: "CARD", cardLast4: "1234" }],
  categories: [
    { id: "category-food", name: "食費", archived: false },
    { id: "category-daily", name: "日用品", archived: false },
  ],
  defaultAllocation: [],
};

const tags: Tag[] = [
  { id: "tag-regular", householdId: household.id, name: "定期購入", archived: false, revision: 1 },
  { id: "tag-review", householdId: household.id, name: "要確認", archived: false, revision: 1 },
];

function FilterStory({
  initialFilters,
  searchCommitDelay = 0,
  cancelFirstSearch = false,
  showAppliedSearch = false,
}: {
  initialFilters: LedgerSearch;
  searchCommitDelay?: number;
  cancelFirstSearch?: boolean;
  showAppliedSearch?: boolean;
}) {
  const [filters, setFilters] = useState(initialFilters);
  const [filtersReset, setFiltersReset] = useState(0);
  const disclosureButton = useRef<HTMLButtonElement>(null);
  const cancelledSearch = useRef(false);

  return (
    <div style={{ width: "min(1080px, 92vw)" }}>
      <LedgerFilters
        household={household}
        filters={filters}
        tags={tags}
        filtersReset={filtersReset}
        disclosureButton={disclosureButton}
        onClearFilters={() => {
          setFiltersReset((current) => current + 1);
          setFilters((current) => ({ ...current, ...defaultLedgerFilters }));
          disclosureButton.current?.focus();
        }}
        onFiltersChange={(updates) => {
          if (cancelFirstSearch && "search" in updates && !cancelledSearch.current) {
            cancelledSearch.current = true;
            return;
          }
          const apply = () => setFilters((current) => ({ ...current, ...updates }));
          if (searchCommitDelay && "search" in updates) setTimeout(apply, searchCommitDelay);
          else apply();
        }}
        onViewModeChange={(viewMode) =>
          setFilters((current) => ({ ...current, recordMode: "purchases", viewMode }))
        }
      />
      {(searchCommitDelay > 0 || cancelFirstSearch || showAppliedSearch) && (
        <output aria-label="適用した検索語">{filters.search}</output>
      )}
    </div>
  );
}

const meta = {
  title: "Pages/Ledger/Filters",
  component: FilterStory,
  args: { initialFilters: defaultLedgerSearch },
  parameters: { layout: "padded" },
} satisfies Meta<typeof FilterStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Purchases: Story = {};

export const ImeSearch: Story = { args: { showAppliedSearch: true } };

export const DelayedSearch: Story = {
  args: { initialFilters: { ...defaultLedgerSearch, search: "米" }, searchCommitDelay: 150 },
};

export const CancelledSearch: Story = {
  args: { initialFilters: { ...defaultLedgerSearch, search: "米" }, cancelFirstSearch: true },
};

export const FilteredPurchases: Story = {
  args: {
    initialFilters: {
      ...defaultLedgerSearch,
      search: "牛乳",
      fromMonth: "2026-05",
      toMonth: "2026-06",
      categoryFilter: "category-food",
      accountFilter: "account-card",
      tagFilter: "tag-regular",
      minimumAmount: "1000",
    },
  },
};

export const UnmatchedObservations: Story = {
  args: {
    initialFilters: {
      ...defaultLedgerSearch,
      recordMode: "observations",
      observationSourceFilter: "EMAIL",
    },
  },
};

export const UnclassifiedPurchases: Story = {
  args: {
    initialFilters: {
      ...defaultLedgerSearch,
      categoryFilter: "__uncategorized",
      fromMonth: "2026-06",
      toMonth: "2026-06",
    },
  },
};
