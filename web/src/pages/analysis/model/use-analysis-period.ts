import { useState } from "react";

import type { AnalysisSearch } from "./analysis-search";

import { japanMonth } from "../../../shared/lib";

const monthRange = (current: string, count: number) => {
  const [year = 0, month = 1] = current.split("-").map(Number);
  const endIndex = year * 12 + month - 1;
  return Array.from({ length: count }, (_, index) => {
    const serial = endIndex - count + index + 1;
    return `${Math.floor(serial / 12)}-${String((serial % 12) + 1).padStart(2, "0")}`;
  });
};

export function exclusiveMonthEnd(month: string) {
  const [year = 0, monthNumber = 1] = month.split("-").map(Number);
  const endYear = year + Math.floor(monthNumber / 12);
  const endMonth = (monthNumber % 12) + 1;
  return `${endYear}-${String(endMonth).padStart(2, "0")}-01T00:00:00+09:00`;
}

export function analysisMonths(filters: AnalysisSearch, currentMonth: string) {
  const period = filters.period ?? 6;
  const annualYear = filters.year ?? Number(currentMonth.slice(0, 4));
  return period === "annual"
    ? monthRange(`${annualYear}-12`, 12)
    : monthRange(period === 1 ? (filters.month ?? currentMonth) : currentMonth, period);
}

export function useAnalysisPeriod(
  search?: AnalysisSearch,
  onSearchChange?: (update: AnalysisSearch) => void,
) {
  const [currentMonth] = useState(() => japanMonth(new Date()));
  const [localSearch, setLocalSearch] = useState<AnalysisSearch>({});
  const filters = search ?? localSearch;
  const update =
    onSearchChange ?? ((next) => setLocalSearch((previous) => ({ ...previous, ...next })));
  const period = filters.period ?? 6;
  const annual = period === "annual";
  const annualYear = filters.year ?? Number(currentMonth.slice(0, 4));
  const months = analysisMonths(filters, currentMonth);

  return {
    annual,
    annualYear,
    currentMonth,
    period,
    dimension: filters.dimension ?? "category",
    itemMetric: filters.price ?? "amount",
    update,
    months,
  };
}
