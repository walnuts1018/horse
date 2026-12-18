import type { Purchase } from "../../../shared/api";

import { purchaseDateInputValue } from "../../../entities/purchase";
import { formatTokyoDateTimeLocal } from "../../../shared/lib";

export type PurchaseDraft = {
  merchant: string;
  occurredAt: string;
  datePrecision: Purchase["datePrecision"];
  paymentAllocations: Array<{ key: string; paymentAccountId: string; amountYen: string }>;
};

export function createPurchaseDraft(purchase: Purchase): PurchaseDraft {
  if (purchase.datePrecision === "DATE_ONLY") {
    return {
      merchant: purchase.merchant,
      occurredAt: purchaseDateInputValue(purchase.occurredAt),
      datePrecision: purchase.datePrecision,
      paymentAllocations: purchase.paymentAllocations.map((payment) => ({
        key: crypto.randomUUID(),
        paymentAccountId: payment.paymentAccountId,
        amountYen: String(payment.amountYen),
      })),
    };
  }
  return {
    merchant: purchase.merchant,
    // DATE_ONLY と同じ Asia/Tokyo 基準に揃え、ブラウザのタイムゾーンで表示がずれないようにする。
    occurredAt: formatTokyoDateTimeLocal(purchase.occurredAt),
    datePrecision: purchase.datePrecision,
    paymentAllocations: purchase.paymentAllocations.map((payment) => ({
      key: crypto.randomUUID(),
      paymentAccountId: payment.paymentAccountId,
      amountYen: String(payment.amountYen),
    })),
  };
}
