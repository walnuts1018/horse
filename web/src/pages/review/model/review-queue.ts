import type { Purchase } from "../../../shared/api";

export function pendingPurchasesByAmount<
  T extends Pick<Purchase, "id" | "reviewStatus" | "totalYen" | "occurredAt">,
>(purchases: readonly T[], hidden: ReadonlySet<string>) {
  return (
    purchases
      .filter(({ id, reviewStatus }) => reviewStatus === "PENDING" && !hidden.has(id))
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
