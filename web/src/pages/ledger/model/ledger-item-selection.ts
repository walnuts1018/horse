export function selectableLedgerItemIds(
  purchases: Array<{ status: string; reviewStatus?: string; items: Array<{ id: string }> }>,
): Set<string> {
  return new Set(
    purchases.flatMap((purchase) =>
      purchase.status === "CLOSED" || purchase.reviewStatus === "REJECTED"
        ? []
        : purchase.items.map((item) => item.id),
    ),
  );
}
