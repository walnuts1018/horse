const yenFormatter = new Intl.NumberFormat("ja-JP", {
  style: "currency",
  currency: "JPY",
  maximumFractionDigits: 0,
});

export function formatYen(amount = 0): string {
  return yenFormatter.format(amount);
}

export function formatRecordedAmountYen(amount: number | null): string {
  return amount === null ? "金額不明" : formatYen(amount);
}
