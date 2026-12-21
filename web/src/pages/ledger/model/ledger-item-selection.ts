export function canSelectLedgerItems(purchase: {
  payer?: unknown;
  status: string;
  reviewStatus?: string | null;
}): boolean {
  return (
    !purchase.payer &&
    purchase.status !== "CLOSED" &&
    purchase.reviewStatus !== "REJECTED" &&
    purchase.reviewStatus !== "DELETED"
  );
}

export function selectableLedgerItemIds(
  purchases: Array<Parameters<typeof canSelectLedgerItems>[0] & { items: Array<{ id: string }> }>,
): Set<string> {
  return new Set(
    purchases.flatMap((purchase) =>
      canSelectLedgerItems(purchase) ? purchase.items.map((item) => item.id) : [],
    ),
  );
}
