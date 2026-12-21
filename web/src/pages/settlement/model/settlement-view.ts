import type { Settlement } from "../../../shared/api";

import { MAX_YEN } from "../../../shared/lib";

export function settlementTotalDue(settlement: Settlement | null): number {
  return settlementFundingDue(settlement?.lines ?? []);
}

export function settlementFundingDue(lines: readonly { amountDueYen: number }[]): number {
  return lines.reduce((total, line) => total + Math.max(line.amountDueYen, 0), 0);
}

export function settlementPeriodLabel(period: string): string {
  return `${period.replace("-", "年")}月`;
}

export { formatYen as formatSettlementYen } from "../../../shared/lib";

export function normalizeSettlementYen(value: string): string {
  const normalized = value.normalize("NFKC").trim();
  const yen = /^¥?([0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)円?$/.exec(normalized);
  return yen?.[1] ? yen[1].replaceAll(",", "") : normalized;
}

export function parseSettlementYen(value: string): number | null {
  const digits = normalizeSettlementYen(value).trim();
  if (!/^\d+$/.test(digits)) return null;
  const amount = Number(digits);
  return Number.isSafeInteger(amount) && amount > 0 && amount <= MAX_YEN ? amount : null;
}
