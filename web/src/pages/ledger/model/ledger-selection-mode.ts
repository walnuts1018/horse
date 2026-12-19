import type { Purchase } from "../../../shared/api";

export type LedgerSelectionTarget = { kind: "purchases" } | { kind: "items"; purchaseId?: string };

export type LedgerSelectionMode = LedgerSelectionTarget & { range: boolean };

export type LedgerSelectionProps = {
  selectionMode: LedgerSelectionMode | null;
  onSelectionModeChange: (target: LedgerSelectionTarget | null) => void;
  onSelectionRangeChange: () => void;
};

export function purchaseSelectionAction(
  purchase: Pick<Purchase, "payer" | "status" | "reviewStatus">,
) {
  if (
    purchase.status === "CLOSED" ||
    purchase.reviewStatus === "REJECTED" ||
    purchase.reviewStatus === "DELETED"
  ) {
    return null;
  }
  if (!purchase.payer) return "edit";
  return purchase.payer.kind !== "UNKNOWN" &&
    purchase.status === "POSTED" &&
    purchase.reviewStatus === "CONFIRMED"
    ? "merge"
    : null;
}
