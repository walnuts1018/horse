import { z } from "zod";

export type ObservationRow = {
  external_line_id: string;
  transaction_kind: string;
  merchant: string;
  occurred_at?: string;
  occurred_on?: string;
  source_period?: { start: string; end: string };
  amount_yen?: number;
  external_order_id?: string;
  external_transaction_id?: string;
  card_last4?: string;
  description?: string;
};

type ImportRequest = {
  sourceKind: string;
  externalSource: string;
  documentId?: string;
  input: { kind: "rows"; rows: ObservationRow[] } | { kind: "delimited"; text: string };
};

const preview = z.object({
  rows: z.array(
    z.object({
      externalLineId: z.string(),
      transactionKind: z.string(),
      merchant: z.string(),
      occurredAt: z.string().nullable(),
      occurredOn: z.string().nullable(),
      amountYen: z.number().nullable(),
    }),
  ),
});
const result = z.object({ created: z.number().int(), existing: z.number().int() });
const serverError = z.object({ error: z.string() });

export type ObservationPreview = z.infer<typeof preview>;
type ImportResult = z.infer<typeof result>;
export type { ImportRequest };

async function send(householdId: string, request: ImportRequest, isPreview: boolean) {
  const response = await fetch(`/purchases/observation-import/${encodeURIComponent(householdId)}`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ ...request, preview: isPreview }),
  });
  const payload: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const detail = serverError.safeParse(payload);
    if (detail.success) throw new Error(detail.data.error);
    if (response.status === 413)
      throw new Error("明細のデータ量が多すぎます。分けて入力してください。");
    if (response.status === 404) throw new Error("家計簿または添付が見つかりません。");
    throw new Error("明細を登録できませんでした。時間をおいて再試行してください。");
  }
  return payload;
}

export async function previewObservations(householdId: string, request: ImportRequest) {
  return preview.parse(await send(householdId, request, true));
}

export async function registerObservations(householdId: string, request: ImportRequest) {
  return result.parse(await send(householdId, request, false));
}

export function observationImportNotice({ created, existing }: ImportResult) {
  return [created ? `${created}件登録しました` : "", existing ? `${existing}件は登録済み` : ""]
    .filter(Boolean)
    .join("・");
}
