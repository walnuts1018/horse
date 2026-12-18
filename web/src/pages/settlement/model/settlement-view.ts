import type { Settlement } from "../../../shared/api";

export function settlementTotalDue(settlement: Settlement | null): number {
  return settlementFundingDue(settlement?.lines ?? []);
}

export function settlementFundingDue(lines: readonly { amountDueYen: number }[]): number {
  return lines.reduce((total, line) => total + Math.max(line.amountDueYen, 0), 0);
}

export function settlementPeriodLabel(period: string): string {
  return `${period.replace("-", "年")}月`;
}

export function formatSettlementYen(amount = 0): string {
  return new Intl.NumberFormat("ja-JP", {
    style: "currency",
    currency: "JPY",
    maximumFractionDigits: 0,
  }).format(amount);
}

const maxYen = 1_000_000_000_000;

export function normalizeSettlementYen(value: string): string {
  return value.replace(/[０-９]/g, (digit) => String(digit.charCodeAt(0) - "０".charCodeAt(0)));
}

export function parseSettlementYen(value: string): number | null {
  const digits = normalizeSettlementYen(value).trim();
  if (!/^\d+$/.test(digits)) return null;
  const amount = Number(digits);
  return Number.isSafeInteger(amount) && amount > 0 && amount <= maxYen ? amount : null;
}
