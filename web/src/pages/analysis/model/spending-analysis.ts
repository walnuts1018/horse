import { categoryColors } from "../../../shared/api";

export type SpendingRow = {
  period: string;
  categoryId: string | null | undefined;
  categoryName: string | null | undefined;
  amountYen: number;
  expenseYen: number;
  refundYen: number;
};

const toMonthIndex = (month: string) => Number(month.slice(0, 4)) * 12 + Number(month.slice(5)) - 1;
const earliestMonth = toMonthIndex("1000-01");
const latestMonth = toMonthIndex("9999-12");

function fromMonthIndex(index: number) {
  const year = Math.floor(index / 12);
  return `${year}-${String((index % 12) + 1).padStart(2, "0")}`;
}

export function spendingMonth(value: unknown): string | undefined {
  return typeof value === "string" && /^[1-9]\d{3}-(?:0[1-9]|1[0-2])$/u.test(value)
    ? value
    : undefined;
}

export function shiftSpendingMonth(month: string, by: number) {
  const index = toMonthIndex(month) + by;
  return index >= earliestMonth && index <= latestMonth ? fromMonthIndex(index) : undefined;
}

export function spendingMonths(month: string) {
  const last = toMonthIndex(month);
  const first = Math.max(earliestMonth, last - 5);
  return Array.from({ length: last - first + 1 }, (_, i) => fromMonthIndex(first + i));
}

export const monthLabel = (month: string) => `${month.slice(0, 4)}年${Number(month.slice(5))}月`;

export const spendingLedgerPeriod = (month: string, includePending: boolean) =>
  ({
    fromMonth: month,
    toMonth: month,
    spendingScope: includePending ? "INCLUDING_PENDING" : "CONFIRMED",
  }) as const;

export const spendingLedgerSearch = (
  month: string,
  categoryId: string | null | undefined,
  includePending: boolean,
) => {
  const { spendingScope, ...period } = spendingLedgerPeriod(month, includePending);
  return { ...period, categoryFilter: categoryId ?? "__uncategorized", spendingScope };
};

type SpendingCategory = SpendingRow & { key: string; color: number };
type SpendingTotals = { expenseYen: number; refundYen: number; amountYen: number };

function add(
  { expenseYen, refundYen, amountYen }: SpendingTotals,
  row: SpendingTotals,
): SpendingTotals {
  return {
    expenseYen: expenseYen + row.expenseYen,
    refundYen: refundYen + row.refundYen,
    amountYen: amountYen + row.amountYen,
  };
}

const zero: SpendingTotals = { expenseYen: 0, refundYen: 0, amountYen: 0 };
const categoryKey = (row: SpendingRow) => row.categoryId ?? "__uncategorized";

export function spendingSeries(
  months: readonly string[],
  rows: readonly SpendingRow[],
  colors: Readonly<Record<string, number>> = {},
  knownCategoryIds: readonly string[] = [],
) {
  const byMonth = new Map(months.map((month) => [month, new Map<string, SpendingRow>()]));
  const categoryTotals = new Map<string, number>();
  for (const row of rows) {
    const entries = byMonth.get(row.period);
    if (!entries) continue;
    const key = categoryKey(row);
    const previous = entries.get(key);
    entries.set(key, previous ? { ...row, ...add(previous, row) } : row);
    categoryTotals.set(key, (categoryTotals.get(key) ?? 0) + row.expenseYen + row.refundYen);
  }
  const keysBySize = Array.from(categoryTotals.entries());
  keysBySize.sort(([a, av], [b, bv]) => bv - av || a.localeCompare(b));
  const categoryOrder = new Map(keysBySize.map(([key], index) => [key, index]));
  const stableColorOrder = new Map(
    knownCategoryIds
      .toSorted((left, right) => left.localeCompare(right))
      .map((id, index) => [id, index]),
  );
  const defaultColor = (key: string) => {
    const position = stableColorOrder.get(key);
    if (position !== undefined) return position % categoryColors.length;
    const code = Array.from(key).reduce(
      (index, char) => (index * 31 + (char.codePointAt(0) ?? 0)) % categoryColors.length,
      0,
    );
    return code;
  };
  return Array.from(byMonth, ([month, entries]) => {
    const categories: SpendingCategory[] = Array.from(entries, ([key, row]) => ({
      ...row,
      key,
      color: colors[key] ?? defaultColor(key),
    }));
    categories.sort((a, b) => (categoryOrder.get(a.key) ?? 0) - (categoryOrder.get(b.key) ?? 0));
    return { month, categories, ...categories.reduce(add, zero) };
  });
}

const percent = new Intl.NumberFormat("ja-JP", { style: "percent", maximumFractionDigits: 1 });

export function expenseShare(amount: number, total: number) {
  if (!total) return "—";
  const ratio = amount / total;
  if (ratio > 0 && ratio < 0.001) return "0.1%未満";
  if (amount < total && ratio > 0.999) return "99.9%超";
  return percent.format(ratio);
}
