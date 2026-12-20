import type { Purchase } from "../../../shared/api";

import { recordedDateFields } from "./detail-correction";

export type PurchaseDraft = {
  merchant: string;
  occurredAt: string;
  datePrecision: Purchase["datePrecision"];
  paymentAllocations: Array<{ key: string; paymentAccountId: string; amountYen: string }>;
};

export function createPurchaseDraft(purchase: Purchase): PurchaseDraft {
  const { day, time } = recordedDateFields(purchase);
  return {
    merchant: purchase.merchant,
    occurredAt: time ? `${day}T${time}` : day,
    datePrecision: purchase.datePrecision,
    paymentAllocations: purchase.paymentAllocations.map((payment) => ({
      key: crypto.randomUUID(),
      paymentAccountId: payment.paymentAccountId,
      amountYen: String(payment.amountYen),
    })),
  };
}
