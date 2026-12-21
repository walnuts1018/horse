import type { PurchaseChangesSubscription } from "..";

export type PurchaseChange = PurchaseChangesSubscription["response"]["purchaseChanges"];

export type PurchaseChangeFilters = {
  from?: string;
  to?: string;
  origin?: string;
  reviewStatus?: string;
  hasEvidence?: boolean;
  hasLedgerFilter?: boolean;
  itemMode?: boolean;
  search?: string;
  categoryId?: string;
  uncategorized?: boolean;
  tagId?: string;
  paymentAccountId?: string;
  poolId?: string;
  minimumAmount?: number | null;
  maximumAmount?: number | null;
};

/**
 * 購入の変更が現在の絞り込み結果に影響し得るかを判定する。
 * 種類ごとに分岐し、新しい購入イベントが増えたときはコンパイルエラーで気付けるよう網羅する。
 */
export function purchaseChangeAffectsMembership(
  change: PurchaseChange,
  filters: PurchaseChangeFilters,
): boolean {
  const hasField = (field: PurchaseChange["changedFields"][number]) =>
    change.changedFields.includes(field);
  const hasSearch = Boolean(filters.search?.trim());
  const hasAmountFilter = filters.minimumAmount != null || filters.maximumAmount != null;
  const hasCategoryFilter = Boolean(filters.categoryId) || Boolean(filters.uncategorized);
  const hasPurchaseLevelFilter =
    Boolean(filters.origin) || Boolean(filters.reviewStatus) || filters.hasEvidence !== undefined;

  if (filters.hasLedgerFilter || hasField("OTHER")) return true;

  switch (change.kind) {
    case "CREATED":
    case "POSTED":
      return true;
    case "CORRECTED":
      // 一覧は訂正額と返金可能額も表示するため、金額絞り込みの有無に関わらず再取得する。
      return true;
    case "UPDATED":
      return (
        hasPurchaseLevelFilter ||
        hasField("REVIEW_STATUS") ||
        hasField("OCCURRED_AT") ||
        hasField("CORRECTION") ||
        (hasSearch && hasField("MERCHANT")) ||
        (Boolean(filters.paymentAccountId) && hasField("PAYMENT_ALLOCATIONS"))
      );
    case "ITEM_UPDATED":
    case "ITEM_DELETED":
      return (
        (filters.itemMode === true && change.kind === "ITEM_DELETED") ||
        (hasSearch && hasField("NAME")) ||
        (hasAmountFilter && (hasField("AMOUNT_YEN") || hasField("DELETED"))) ||
        (hasCategoryFilter && (hasField("CATEGORY_ID") || hasField("DELETED"))) ||
        (Boolean(filters.tagId) && (hasField("TAGS") || hasField("DELETED"))) ||
        (Boolean(filters.poolId) && (hasField("ALLOCATIONS") || hasField("DELETED"))) ||
        (change.kind === "ITEM_DELETED" &&
          Boolean(
            hasSearch ||
            filters.categoryId ||
            filters.uncategorized ||
            filters.tagId ||
            filters.poolId ||
            hasAmountFilter,
          ))
      );
    case "%future added value":
      return false;
  }
}
