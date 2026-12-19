import { z } from "zod";

export type PurchaseMergeVersion = { purchase_id: string; revision: number };
type PurchaseMergeSelection = {
  household_id: string;
  destination: PurchaseMergeVersion;
  sources: PurchaseMergeVersion[];
  occurred_at?: string;
};

const version = z.object({ purchase_id: z.string(), revision: z.number().int().positive() });
const previewResponse = z.object({
  execution_arguments: z.object({
    selection: z.object({
      household_id: z.string(),
      destination: version,
      sources: z.array(version),
      occurred_at: z.string().nullable(),
    }),
    expected: z.object({
      occurred_at: z.string(),
      date_precision: z.string(),
      total_yen: z.number().int(),
      member_amounts: z.record(z.string(), z.number().int()),
      item_count: z.number().int(),
      affected_proposal_ids: z.array(z.string()),
      evidence_count: z.number().int(),
      evidence_fingerprint: z.string(),
    }),
    idempotency_key: z.string(),
    summary: z.string(),
  }),
});
const appliedResponse = z.object({
  purchase_id: z.string(),
  revision: z.number().int().positive(),
});

export type PurchaseMergeExecution = z.infer<typeof previewResponse>["execution_arguments"];

async function request<T>(path: string, input: unknown, schema: z.ZodType<T>): Promise<T> {
  const response = await fetch(path, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  const payload: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const error = z.object({ message: z.string() }).safeParse(payload);
    throw new Error(error.success ? error.data.message : "会計の統合を処理できませんでした。");
  }
  return schema.parse(payload);
}

export async function previewPurchaseMerge(input: PurchaseMergeSelection) {
  return (await request("/purchases/merge/preview", input, previewResponse)).execution_arguments;
}

export async function applyPurchaseMerge(input: PurchaseMergeExecution) {
  return request("/purchases/merge", input, appliedResponse);
}
