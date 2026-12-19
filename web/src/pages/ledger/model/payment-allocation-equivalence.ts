export type PaymentAllocationAmount = { paymentAccountId: string; amountYen: number };

function totalsByAccount(allocations: readonly PaymentAllocationAmount[]) {
  const totals = new Map<string, number>();
  for (const { paymentAccountId, amountYen } of allocations) {
    totals.set(paymentAccountId, (totals.get(paymentAccountId) ?? 0) + amountYen);
  }
  return totals;
}

/**
 * 支払配分を口座ごとの合計金額で比較する。
 * 配列の順序や同一口座の分割方法が変わっただけでは保存対象にしない。
 */
export function samePaymentAllocations(
  left: readonly PaymentAllocationAmount[],
  right: readonly PaymentAllocationAmount[],
): boolean {
  const leftTotals = totalsByAccount(left);
  const rightTotals = totalsByAccount(right);
  if (leftTotals.size !== rightTotals.size) return false;
  for (const [accountId, amount] of leftTotals) {
    if (rightTotals.get(accountId) !== amount) return false;
  }
  return true;
}
