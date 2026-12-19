import { isOneOf } from "../../../shared/lib";

const dimensions = ["category", "merchant", "item", "pool", "account", "member"] as const;
const priceMetrics = ["amount", "effective", "printed"] as const;
const periods = [1, 3, 6, 12, "annual"] as const;

export type AnalysisSearch = {
  dimension?: (typeof dimensions)[number];
  price?: (typeof priceMetrics)[number];
  period?: (typeof periods)[number];
  year?: number;
  month?: string;
};

export function parseAnalysisPeriod(value: unknown) {
  return periods.find((period) => value === period || value === String(period));
}

export function parseAnalysisSearch(search: Record<string, unknown>): AnalysisSearch {
  const result: AnalysisSearch = {};
  if (typeof search.dimension === "string" && isOneOf(search.dimension, dimensions)) {
    result.dimension = search.dimension;
  }
  if (typeof search.price === "string" && isOneOf(search.price, priceMetrics)) {
    result.price = search.price;
  }
  const period = parseAnalysisPeriod(search.period);
  if (period !== undefined) result.period = period;
  if (
    period === 1 &&
    typeof search.month === "string" &&
    /^[1-9]\d{3}-(?:0[1-9]|1[0-2])$/.test(search.month)
  ) {
    result.month = search.month;
  }
  if (
    typeof search.year === "number" &&
    Number.isInteger(search.year) &&
    search.year >= 1000 &&
    search.year <= 9999
  ) {
    result.year = search.year;
  }
  return result;
}
