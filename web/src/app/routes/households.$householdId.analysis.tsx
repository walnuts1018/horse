import { useQuery } from "@tanstack/react-query";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { startTransition, Suspense, useState } from "react";

import {
  analysisMonths,
  parseAnalysisSearch,
  useSpendingAnalysis,
  MerchantSpending,
  SpendingAnalysis,
  SpendingAuditExport,
  SpendingCharts,
  spendingMonth,
  spendingMonths,
  type AnalysisSearch,
} from "../../pages/analysis";
import { parseLedgerSearch, serializeLedgerSearch } from "../../pages/ledger";
import { categoryColorQuery, type Household } from "../../shared/api";
import { japanMonth } from "../../shared/lib";
import { useHouseholdRouteContext } from "../household-route-context";

type AnalysisRouteSearch = AnalysisSearch &
  ReturnType<typeof serializeLedgerSearch> & {
    month?: string;
    includePending?: true;
  };

export const Route = createFileRoute("/households/$householdId/analysis")({
  validateSearch: (search: Record<string, unknown>): AnalysisRouteSearch => ({
    ...serializeLedgerSearch(parseLedgerSearch(search)),
    ...parseAnalysisSearch(search),
    month: spendingMonth(search.month),
    includePending: search.includePending === true ? (true as const) : undefined,
  }),
  beforeLoad: ({ params, search }) => {
    const {
      dimension,
      price,
      period,
      year,
      month,
      includePending: _includePending,
      ...filters
    } = search;
    if (
      !Object.keys(filters).length &&
      (!dimension || dimension === "category") &&
      !price &&
      !year &&
      (!period || period === 1)
    )
      return;
    const months = analysisMonths({ period, year, month }, japanMonth(new Date()));
    throw redirect({
      to: "/households/$householdId/ledger",
      params,
      search: serializeLedgerSearch(
        parseLedgerSearch({
          ...filters,
          viewMode: filters.viewMode ?? (dimension === "item" ? "items" : undefined),
          fromMonth: filters.fromMonth ?? months[0],
          toMonth: filters.toMonth ?? months.at(-1),
        }),
      ),
      replace: true,
    });
  },
  component: HouseholdAnalysis,
});

function HouseholdAnalysis() {
  const { household } = useHouseholdRouteContext();
  const search = Route.useSearch();
  const navigate = Route.useNavigate();
  const [current] = useState(() => japanMonth(new Date()));
  if (!household) return null;
  const legacyAnchor = analysisMonths(search, current).at(-1);
  const month = search.month ?? legacyAnchor ?? current;
  const includePending = search.includePending === true;
  const currentWindow = spendingMonths(current);
  const months = currentWindow.includes(month) ? currentWindow : spendingMonths(month);
  const changeSelection = ({
    month: nextMonth,
    includePending: nextPending,
  }: {
    month: string;
    includePending: boolean;
  }) => {
    startTransition(() => {
      void navigate({
        search: { month: nextMonth, includePending: nextPending ? true : undefined },
        resetScroll: false,
      });
    });
  };
  return (
    <SpendingAnalysis
      month={month}
      includePending={includePending}
      onSelection={changeSelection}
      footerAction={
        <SpendingAuditExport
          key={household.id}
          householdId={household.id}
          month={month}
          includePending={includePending}
        />
      }
    >
      <Suspense fallback={<output className="spending-loading">支出を集計しています…</output>}>
        <HouseholdSpending
          householdId={household.id}
          month={month}
          months={months}
          includePending={includePending}
          onSelection={changeSelection}
          categories={household.categories}
        />
      </Suspense>
      <MerchantSpending householdId={household.id} month={month} includePending={includePending} />
    </SpendingAnalysis>
  );
}

function HouseholdSpending({
  householdId,
  month,
  months,
  includePending,
  onSelection,
  categories,
}: {
  householdId: string;
  month: string;
  months: readonly string[];
  categories: Household["categories"];
  includePending: boolean;
  onSelection: (next: { month: string; includePending: boolean }) => void;
}) {
  const colors = useQuery(categoryColorQuery(householdId));
  const data = useSpendingAnalysis({
    householdId,
    from: months[0] ?? month,
    to: months.at(-1) ?? month,
    includePending,
  });
  return (
    <SpendingCharts
      householdId={householdId}
      month={month}
      months={months}
      includePending={includePending}
      onSelection={onSelection}
      rows={data.monthlyCategorySpending}
      colors={colors.data}
      categories={categories}
      pendingWithoutItemsCount={
        data.monthlySpendingCoverage?.find((row) => row.period === month)?.pendingWithoutItemsCount
      }
    />
  );
}
