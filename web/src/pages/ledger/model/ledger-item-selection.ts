import type { Purchase } from "../../../shared/api";

type SelectablePurchase = Pick<
  Purchase,
  "status" | "reviewStatus" | "payer" | "recordedAdjustments"
>;
type SelectionKind = "legacy" | "recorded";

function selectionKind(purchase: SelectablePurchase): SelectionKind | null {
  if (
    purchase.status === "CLOSED" ||
    purchase.reviewStatus === "REJECTED" ||
    purchase.reviewStatus === "DELETED"
  ) {
    return null;
  }
  if (!purchase.payer) return "legacy";
  if (
    purchase.status === "POSTED" &&
    purchase.reviewStatus === "CONFIRMED" &&
    (purchase.payer.kind === "MEMBER" || purchase.payer.kind === "SHARED") &&
    !purchase.recordedAdjustments?.some(({ cancelledItemId }) => !cancelledItemId)
  ) {
    return "recorded";
  }
  return null;
}

export function ledgerItemSelectionModes(
  purchases: Array<SelectablePurchase & { items: Array<{ id: string }> }>,
) {
  const modes = new Map<string, SelectionKind>();
  for (const purchase of purchases) {
    const kind = selectionKind(purchase);
    if (!kind) continue;
    const cancelled = new Set(
      purchase.recordedAdjustments?.map(({ cancelledItemId }) => cancelledItemId),
    );
    for (const item of purchase.items) {
      if (!cancelled.has(item.id)) modes.set(item.id, kind);
    }
  }
  return modes;
}
