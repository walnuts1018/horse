import type { Purchase } from "../../../shared/api";

export function isLocallyHandled(
  purchase: Pick<Purchase, "id" | "revision">,
  handled: ReadonlyMap<string, number>,
) {
  const revision = handled.get(purchase.id);
  return revision !== undefined && purchase.revision <= revision;
}

export function pendingPurchasesByAmount<
  T extends Pick<Purchase, "id" | "revision" | "reviewStatus" | "totalYen" | "occurredAt">,
>(purchases: readonly T[], handled: ReadonlyMap<string, number>) {
  return (
    purchases
      .filter(
        (purchase) => purchase.reviewStatus === "PENDING" && !isLocallyHandled(purchase, handled),
      )
      // ES2022向けのため、絞り込みで新しく作った配列を並べ替える。
      // oxlint-disable-next-line unicorn/no-array-sort
      .sort(
        (left, right) =>
          right.totalYen - left.totalYen ||
          right.occurredAt.localeCompare(left.occurredAt) ||
          left.id.localeCompare(right.id),
      )
  );
}

export function canConfirmPurchase(purchase: Purchase) {
  return purchase.payer
    ? purchase.payer.kind === "SHARED" ||
        (purchase.payer.kind === "MEMBER" && Boolean(purchase.payer.memberId))
    : purchase.paymentAllocations.length > 0;
}
