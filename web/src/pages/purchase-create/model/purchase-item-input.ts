import { z } from "zod";

export const purchaseItemSchema = z.object({
  name: z.string().trim().min(1),
  amount: z.string().regex(/^[1-9]\d*$/),
});

export function normalizeYenDigits(value: string): string {
  const normalized = value.normalize("NFKC").trim();
  const yen = /^¥?([0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)円?$/.exec(normalized);
  return yen?.[1]?.replaceAll(",", "") ?? normalized;
}
