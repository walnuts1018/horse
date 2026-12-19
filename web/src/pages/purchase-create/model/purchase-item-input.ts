import { z } from "zod";

import { MAX_YEN } from "../../../shared/lib";

export const purchaseItemSchema = z.object({
  name: z
    .string()
    .trim()
    .min(1)
    .refine((name) => Array.from(name).length <= 240),
  amount: z
    .string()
    .regex(/^-?\d+$/)
    .refine((amount) => Math.abs(Number(amount)) <= MAX_YEN),
});

export type PurchaseItemInputField = "name" | "amount";

export function invalidPurchaseItemField(
  item: z.input<typeof purchaseItemSchema>,
): PurchaseItemInputField | null {
  const validated = purchaseItemSchema.safeParse(item);
  if (validated.success) return null;
  return validated.error.issues.some((issue) => issue.path[0] === "name") ? "name" : "amount";
}

export function normalizeYenDigits(value: string): string {
  const normalized = value.normalize("NFKC").trim().replace(/^−/, "-");
  const yen = /^(-?)¥?([0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)円?$/.exec(normalized);
  return yen?.[2] ? `${yen[1]}${yen[2].replaceAll(",", "")}` : normalized;
}

export function togglePurchaseAmountSign(value: string): string {
  return value.startsWith("-") ? value.slice(1) : `-${value}`;
}
