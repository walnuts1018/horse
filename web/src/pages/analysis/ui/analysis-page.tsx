import { useQuery } from "@tanstack/react-query";
import { Suspense, useEffect, useState, type ReactNode } from "react";

import type { Household } from "../../../shared/api";
import type { AnalysisSearch } from "../model/analysis-search";
import type { AnalyticsRow } from "../model/purchase-analytics";

import { useHouseholdLedger } from "../../../entities/ledger";
import { categoryColorQuery } from "../../../shared/api";
import { japanMonth } from "../../../shared/lib";
import { InlineError, LoadingState } from "../../../shared/ui";
import { useAnalysisData } from "../model/use-analysis-data";
import { useAnalysisEvidence } from "../model/use-analysis-evidence";
import { useAnalysisPeriod } from "../model/use-analysis-period";
import { AnalysisBreakdown } from "./analysis-breakdown";
import { AnalysisBudgetPanel } from "./analysis-budget-panel";
import { AnalysisControls } from "./analysis-controls";
import { AnalysisEvidencePanel } from "./analysis-evidence-panel";
import { AnalysisLedgerPanel } from "./analysis-ledger-panel";
import { AnalysisSummary } from "./analysis-summary";
import { ItemPricePanel } from "./item-price-panel";
import { RecurringExpensePanel } from "./recurring-expense-panel";

import "./analysis-page.css";

const MAX_AUTO_LEDGER_PAGES = 5;

const sum = (numbers: number[]) => numbers.reduce((total, value) => total + value, 0);
const formatTokyoDate = () =>
  new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Tokyo",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(new Date());
const sorted = <T,>(values: T[], compare: (left: T, right: T) => number): T[] => {
  // ES2022の型定義にtoSortedが含まれないため、複製後にsortする。
  // oxlint-disable-next-line unicorn/no-array-sort
  return [...values].sort(compare);
};
type RenderItemLink = (name: string, fromMonth: string, toMonth: string) => ReactNode;

export function AnalysisPage({
  household,
  search,
  onSearchChange,
  renderItemLink,
}: {
  household: Household;
  search?: AnalysisSearch;
  onSearchChange?: (update: AnalysisSearch) => void;
  renderItemLink?: RenderItemLink;
}) {
  const period = useAnalysisPeriod(search, onSearchChange);
  return (
    <div className="analysis-page">
      <AnalysisControls {...period} />
      <Suspense fallback={<LoadingState label="支出を集計しています" compact />}>
        <AnalysisResults
          key={household.id}
          household={household}
          period={period}
          renderItemLink={renderItemLink}
        />
      </Suspense>
    </div>
  );
}

function AnalysisResults({
  household,
  period,
  renderItemLink,
}: {
  household: Household;
  period: ReturnType<typeof useAnalysisPeriod>;
  renderItemLink?: RenderItemLink;
}) {
  const { annual, annualYear, currentMonth, dimension, itemMetric, months, update } = period;
  const { data: colors } = useQuery(categoryColorQuery(household.id, dimension === "category"));
  const ledger = useHouseholdLedger(household.id, 100);
  const {
    entries: ledgerEntries,
    hasNextPage: hasMoreLedgerEntries,
    loadingMore: loadingMoreLedgerEntries,
    moreError: ledgerError,
    loadMore: loadMoreLedgerEntries,
  } = ledger;
  const startMonth = months[0] ?? currentMonth;
  const hasOlderLedgerEntry = ledgerEntries.some(
    (entry) => japanMonth(new Date(entry.occurredAt)) < startMonth,
  );
  const ledgerHistoryComplete = hasOlderLedgerEntry || !hasMoreLedgerEntries;
  const ledgerScopeKey = `${household.id}:${startMonth}`;
  // 期間を切り替えたら自動読み込みの回数も0から数え直せるよう、スコープごとの回数を保持する。
  const [autoLedgerPages, setAutoLedgerPages] = useState<Record<string, number>>({});
  const autoLoadedLedgerPages = autoLedgerPages[ledgerScopeKey] ?? 0;

  useEffect(() => {
    if (
      hasMoreLedgerEntries &&
      !loadingMoreLedgerEntries &&
      !ledgerError &&
      !hasOlderLedgerEntry &&
      autoLoadedLedgerPages < MAX_AUTO_LEDGER_PAGES
    ) {
      queueMicrotask(() => {
        setAutoLedgerPages((current) => ({
          ...current,
          [ledgerScopeKey]: (current[ledgerScopeKey] ?? 0) + 1,
        }));
      });
      loadMoreLedgerEntries();
    }
  }, [
    autoLoadedLedgerPages,
    hasOlderLedgerEntry,
    hasMoreLedgerEntries,
    ledgerError,
    ledgerScopeKey,
    loadingMoreLedgerEntries,
    loadMoreLedgerEntries,
  ]);
  const finalMonth = months[months.length - 1] ?? startMonth;
  const {
    purchaseAnalytics,
    spending,
    memberSpending,
    hasUnattributedPurchases,
    budgetPeriods,
    recurringExpenses,
    recurringError,
  } = useAnalysisData(household.id, startMonth, finalMonth, dimension);
  const evidence = useAnalysisEvidence(household.id, startMonth, finalMonth);

  const categories = sorted(
    Array.from(
      spending
        .reduce((totals, entry) => {
          const id = entry.categoryId ?? "uncategorized";
          const current = totals.get(id) ?? {
            id,
            name: entry.categoryName ?? "未分類",
            amount: 0,
            count: 0,
          };
          current.amount += entry.amountYen;
          totals.set(id, current);
          return totals;
        }, new Map<string, AnalyticsRow>())
        .values(),
    ),
    (a, b) => b.amount - a.amount,
  );
  const categorySeries = categories.slice(0, 5).map((category) => ({
    id: category.id,
    name: category.name,
  }));
  const remainingCategories = categories.slice(5);
  if (remainingCategories.length > 0) {
    categorySeries.push({ id: "__other", name: "その他" });
  }
  const categoryAmountsByMonth = new Map<string, Map<string, number>>();
  for (const entry of spending) {
    const amounts = categoryAmountsByMonth.get(entry.period) ?? new Map<string, number>();
    const id = entry.categoryId ?? "uncategorized";
    amounts.set(id, (amounts.get(id) ?? 0) + entry.amountYen);
    categoryAmountsByMonth.set(entry.period, amounts);
  }
  const members = Array.from(
    memberSpending
      .reduce((totals, entry) => {
        const current = totals.get(entry.memberId) ?? {
          id: entry.memberId,
          name: entry.memberName,
          amount: 0,
          count: 0,
        };
        current.amount += entry.amountYen;
        current.count += 1;
        totals.set(entry.memberId, current);
        return totals;
      }, new Map<string, AnalyticsRow>())
      .values(),
  );
  const selectedRows =
    dimension === "category"
      ? categories
      : dimension === "member"
        ? members
        : Array.from(purchaseAnalytics.rows[dimension].values());
  const rows = sorted(selectedRows, (a, b) => b.amount - a.amount).slice(0, 8);
  const monthly = months.map((month) => ({
    month,
    amount:
      dimension === "category"
        ? sum(spending.filter((entry) => entry.period === month).map((entry) => entry.amountYen))
        : dimension === "member"
          ? sum(
              memberSpending
                .filter((entry) => entry.period === month)
                .map((entry) => entry.amountYen),
            )
          : sum(
              purchaseAnalytics.monthly[dimension]
                .filter((entry) => entry.month === month)
                .map((entry) => entry.amount),
            ),
  }));
  const total = sum(monthly.map((row) => row.amount));
  const displayedPeriodCount = months.length;
  const max = Math.max(...monthly.map((row) => row.amount), 1);
  const categoryMonthTotals = Array.from(categoryAmountsByMonth.values()).map((amounts) =>
    Array.from(amounts.values()).reduce(
      (totals, amount) => {
        if (amount > 0) totals.positive += amount;
        if (amount < 0) totals.negative -= amount;
        return totals;
      },
      { positive: 0, negative: 0 },
    ),
  );
  const maxCategoryPositive = Math.max(...categoryMonthTotals.map(({ positive }) => positive), 1);
  const maxCategoryNegative = Math.max(...categoryMonthTotals.map(({ negative }) => negative), 1);
  const peakRow = rows[0];
  const loadError = recurringError;
  const [today, setToday] = useState(formatTokyoDate);
  useEffect(() => {
    const timer = window.setInterval(() => setToday(formatTokyoDate()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  const activeRecurringExpenses = recurringExpenses.filter(
    (expense) => expense.startsOn <= today && (!expense.endsOn || expense.endsOn >= today),
  );
  const recurringMonthlyAmount = sum(
    activeRecurringExpenses.map((expense) => {
      if (expense.cadence === "WEEKLY") return Math.round((expense.amountYen * 52) / 12);
      if (expense.cadence === "YEARLY") return Math.round(expense.amountYen / 12);
      return expense.amountYen;
    }),
  );

  return (
    <>
      {loadError && <InlineError message={loadError} />}
      <AnalysisSummary
        annual={annual}
        annualYear={annualYear}
        periodCount={displayedPeriodCount}
        total={total}
        dimension={dimension}
        peakRow={peakRow}
      />
      {dimension === "item" && (
        <ItemPricePanel
          householdId={household.id}
          from={startMonth}
          to={finalMonth}
          rows={purchaseAnalytics.rows.item}
          itemMetric={itemMetric}
          setItemMetric={(price) => update({ price })}
          renderItemName={
            renderItemLink && ((name) => renderItemLink(name, startMonth, finalMonth))
          }
        />
      )}
      <AnalysisBudgetPanel budgetPeriods={budgetPeriods} household={household} />
      <RecurringExpensePanel
        expenses={activeRecurringExpenses}
        monthlyAmount={recurringMonthlyAmount}
      />
      <AnalysisEvidencePanel {...evidence} />
      <AnalysisLedgerPanel
        entries={ledgerEntries}
        months={months}
        complete={ledgerHistoryComplete}
        hasMore={hasMoreLedgerEntries}
        loadingMore={loadingMoreLedgerEntries}
        onLoadMore={loadMoreLedgerEntries}
        error={ledgerError}
      />
      <AnalysisBreakdown
        dimension={dimension}
        monthly={monthly}
        categorySeries={categorySeries}
        colors={colors}
        remainingCategories={remainingCategories}
        categoryAmountsByMonth={categoryAmountsByMonth}
        max={max}
        maxCategoryPositive={maxCategoryPositive}
        maxCategoryNegative={maxCategoryNegative}
        rows={rows}
        hasUnattributedPurchases={hasUnattributedPurchases}
      />
    </>
  );
}
