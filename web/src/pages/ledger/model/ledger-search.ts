import type { PurchaseAmountTarget, PurchasesQuery } from "../../../entities/purchase";
import type {
  Purchase,
  PurchaseReviewStatus,
  SourceKind,
  UnmatchedObservationState,
} from "../../../shared/api";

export const pendingReasonLabels = {
  UNKNOWN_PAYER: "支払い元が未確認",
  MISSING_ALLOCATION: "負担が未設定",
  NEEDS_REVIEW: "明細の確認待ち",
} as const;

export const sourceLabels: Record<SourceKind, string> = {
  RECEIPT: "レシート",
  ORDER: "注文",
  EMAIL: "メール",
  CARD: "カード",
  BANK: "銀行",
};

export type PendingReason = keyof typeof pendingReasonLabels;

export type LedgerSearch = {
  purchaseId: string;
  recordMode: "purchases" | "observations";
  viewMode: "purchases" | "items";
  search: string;
  fromMonth: string;
  toMonth: string;
  categoryFilter: string;
  merchantFilter?: string;
  payerFilter: string;
  allocationFilter: string;
  sourceFilter: SourceKind | "";
  pendingReasonFilter: PendingReason | "";
  poolFilter: string;
  accountFilter: string;
  tagFilter: string;
  originFilter: Purchase["origin"] | "";
  reviewStatusFilter: PurchaseReviewStatus | "";
  spendingScope?: "CONFIRMED" | "INCLUDING_PENDING" | "";
  evidenceFilter: "true" | "false" | "";
  observationSourceFilter: SourceKind | "";
  observationStateFilter: UnmatchedObservationState | "";
  minimumAmount: string;
  maximumAmount: string;
  amountBasis?: "effective";
};

export type LedgerMonthPreset = "thisMonth" | "lastMonth" | "lastThreeMonths";

function formatLedgerMonth(monthIndex: number): string {
  const year = Math.floor(monthIndex / 12);
  const month = (monthIndex % 12) + 1;
  return `${String(year).padStart(4, "0")}-${String(month).padStart(2, "0")}`;
}

export function getLedgerMonthPresetRange(
  preset: LedgerMonthPreset,
  now = new Date(),
): Pick<LedgerSearch, "fromMonth" | "toMonth"> {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Tokyo",
    year: "numeric",
    month: "2-digit",
  }).formatToParts(now);
  const year = Number(parts.find((part) => part.type === "year")?.value);
  const month = Number(parts.find((part) => part.type === "month")?.value);
  const currentMonth = year * 12 + month - 1;
  const offset = preset === "lastMonth" ? 1 : preset === "lastThreeMonths" ? 2 : 0;
  const fromMonthIndex = currentMonth - offset;
  const toMonthIndex = preset === "lastMonth" ? fromMonthIndex : currentMonth;

  return {
    fromMonth: formatLedgerMonth(fromMonthIndex),
    toMonth: formatLedgerMonth(toMonthIndex),
  };
}

export const defaultLedgerFilters = {
  search: "",
  fromMonth: "",
  toMonth: "",
  categoryFilter: "",
  merchantFilter: undefined,
  payerFilter: "",
  allocationFilter: "",
  sourceFilter: "",
  pendingReasonFilter: "",
  poolFilter: "",
  accountFilter: "",
  tagFilter: "",
  originFilter: "",
  reviewStatusFilter: "",
  spendingScope: "",
  evidenceFilter: "",
  observationSourceFilter: "",
  observationStateFilter: "UNMATCHED",
  minimumAmount: "",
  maximumAmount: "",
  amountBasis: undefined,
} satisfies Omit<LedgerSearch, "purchaseId" | "recordMode" | "viewMode">;

export const defaultLedgerSearch: LedgerSearch = {
  ...defaultLedgerFilters,
  purchaseId: "",
  recordMode: "purchases",
  viewMode: "purchases",
};

export function toPurchaseAmountVariables(
  filters: Pick<LedgerSearch, "minimumAmount" | "maximumAmount" | "amountBasis">,
  viewMode: LedgerSearch["viewMode"],
): Pick<PurchasesQuery["variables"]["filter"], "minimumAmount" | "maximumAmount" | "amountTarget"> {
  const amountTarget: PurchaseAmountTarget =
    viewMode === "items"
      ? "ITEM"
      : filters.amountBasis === "effective"
        ? "EFFECTIVE_PURCHASE"
        : "PURCHASE";
  return {
    minimumAmount: filters.minimumAmount ? Number(filters.minimumAmount) : undefined,
    maximumAmount: filters.maximumAmount ? Number(filters.maximumAmount) : undefined,
    amountTarget,
  };
}

function stringValue(value: unknown, maxLength = 200): string {
  return typeof value === "string" ? value.slice(0, maxLength) : "";
}

function monthValue(value: unknown): string {
  if (typeof value !== "string" || !/^\d{4}-(0[1-9]|1[0-2])$/.test(value)) return "";
  return value;
}

export function parseLedgerAmount(value: unknown): string {
  if (typeof value !== "string") return "";
  const text = value.normalize("NFKC").trim().replace(/^¥ */u, "").replace(/ *円$/u, "");
  if (!/^(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)$/u.test(text)) return "";
  const digits = text.replaceAll(",", "");
  return digits.length <= 12 ? String(Number(digits)) : "";
}

function isEnumKey<K extends string>(labels: Record<K, string>, value: string): value is K {
  return Object.hasOwn(labels, value);
}

function enumKey<K extends string>(labels: Record<K, string>, value: unknown): K | "" {
  return typeof value === "string" && isEnumKey(labels, value) ? value : "";
}

export function parseLedgerSearch(search: Record<string, unknown>): LedgerSearch {
  const fromMonth = monthValue(search.fromMonth);
  let toMonth = monthValue(search.toMonth);
  if (fromMonth && toMonth && fromMonth > toMonth) toMonth = "";

  const minimumAmount = parseLedgerAmount(search.minimumAmount);
  let maximumAmount = parseLedgerAmount(search.maximumAmount);
  if (minimumAmount && maximumAmount && Number(minimumAmount) > Number(maximumAmount))
    maximumAmount = "";

  return {
    purchaseId: stringValue(search.purchaseId, 128),
    recordMode: search.recordMode === "observations" ? "observations" : "purchases",
    viewMode: search.viewMode === "items" ? "items" : "purchases",
    search: stringValue(search.search),
    fromMonth,
    toMonth,
    categoryFilter: stringValue(search.categoryFilter, 128),
    merchantFilter: typeof search.merchantFilter === "string" ? search.merchantFilter : undefined,
    payerFilter: stringValue(search.payerFilter, 128),
    allocationFilter: stringValue(search.allocationFilter, 128),
    sourceFilter: enumKey(sourceLabels, search.sourceFilter),
    pendingReasonFilter: enumKey(pendingReasonLabels, search.pendingReasonFilter),
    poolFilter: stringValue(search.poolFilter, 128),
    accountFilter: stringValue(search.accountFilter, 128),
    tagFilter: stringValue(search.tagFilter, 128),
    originFilter:
      search.originFilter === "AI" ||
      search.originFilter === "MANUAL" ||
      search.originFilter === "UNKNOWN"
        ? search.originFilter
        : "",
    reviewStatusFilter:
      search.reviewStatusFilter === "PENDING" ||
      search.reviewStatusFilter === "CONFIRMED" ||
      search.reviewStatusFilter === "REJECTED"
        ? search.reviewStatusFilter
        : "",
    spendingScope:
      search.spendingScope === "CONFIRMED" || search.spendingScope === "INCLUDING_PENDING"
        ? search.spendingScope
        : "",
    evidenceFilter:
      search.evidenceFilter === "true" || search.evidenceFilter === "false"
        ? search.evidenceFilter
        : "",
    observationSourceFilter:
      search.observationSourceFilter === "RECEIPT" ||
      search.observationSourceFilter === "ORDER" ||
      search.observationSourceFilter === "EMAIL" ||
      search.observationSourceFilter === "CARD" ||
      search.observationSourceFilter === "BANK"
        ? search.observationSourceFilter
        : "",
    observationStateFilter:
      search.observationStateFilter === "CONFIRMED" || search.observationStateFilter === "UNMATCHED"
        ? search.observationStateFilter
        : search.observationStateFilter === "ALL"
          ? ""
          : "UNMATCHED",
    minimumAmount,
    maximumAmount,
    ...(search.amountBasis === "effective" ? { amountBasis: "effective" } : {}),
  };
}

export function serializeLedgerSearch(filters: LedgerSearch): Omit<
  Partial<LedgerSearch>,
  "observationStateFilter"
> & {
  observationStateFilter?: UnmatchedObservationState | "ALL";
} {
  const result: Omit<Partial<LedgerSearch>, "observationStateFilter"> & {
    observationStateFilter?: UnmatchedObservationState | "ALL";
  } = {};
  if (filters.purchaseId !== defaultLedgerSearch.purchaseId) result.purchaseId = filters.purchaseId;
  if (filters.recordMode !== defaultLedgerSearch.recordMode) result.recordMode = filters.recordMode;
  if (filters.viewMode !== defaultLedgerSearch.viewMode) result.viewMode = filters.viewMode;
  if (filters.search !== defaultLedgerSearch.search) result.search = filters.search;
  if (filters.fromMonth !== defaultLedgerSearch.fromMonth) result.fromMonth = filters.fromMonth;
  if (filters.toMonth !== defaultLedgerSearch.toMonth) result.toMonth = filters.toMonth;
  if (filters.categoryFilter !== defaultLedgerSearch.categoryFilter)
    result.categoryFilter = filters.categoryFilter;
  if (filters.merchantFilter !== undefined) result.merchantFilter = filters.merchantFilter;
  if (filters.payerFilter) result.payerFilter = filters.payerFilter;
  if (filters.allocationFilter) result.allocationFilter = filters.allocationFilter;
  if (filters.sourceFilter) result.sourceFilter = filters.sourceFilter;
  if (filters.pendingReasonFilter) result.pendingReasonFilter = filters.pendingReasonFilter;
  if (filters.poolFilter !== defaultLedgerSearch.poolFilter) result.poolFilter = filters.poolFilter;
  if (filters.accountFilter !== defaultLedgerSearch.accountFilter)
    result.accountFilter = filters.accountFilter;
  if (filters.tagFilter !== defaultLedgerSearch.tagFilter) result.tagFilter = filters.tagFilter;
  if (filters.originFilter !== defaultLedgerSearch.originFilter)
    result.originFilter = filters.originFilter;
  if (filters.reviewStatusFilter !== defaultLedgerSearch.reviewStatusFilter)
    result.reviewStatusFilter = filters.reviewStatusFilter;
  if (filters.spendingScope) result.spendingScope = filters.spendingScope;
  if (filters.evidenceFilter !== defaultLedgerSearch.evidenceFilter)
    result.evidenceFilter = filters.evidenceFilter;
  if (filters.observationSourceFilter !== defaultLedgerSearch.observationSourceFilter)
    result.observationSourceFilter = filters.observationSourceFilter;
  if (filters.minimumAmount !== defaultLedgerSearch.minimumAmount)
    result.minimumAmount = filters.minimumAmount;
  if (filters.maximumAmount !== defaultLedgerSearch.maximumAmount)
    result.maximumAmount = filters.maximumAmount;
  if (filters.amountBasis === "effective") result.amountBasis = filters.amountBasis;
  if (filters.observationStateFilter !== defaultLedgerSearch.observationStateFilter)
    result.observationStateFilter = filters.observationStateFilter || "ALL";
  return result;
}
