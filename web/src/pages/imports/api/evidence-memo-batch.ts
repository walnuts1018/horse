import { z } from "zod";

const itemSchema = z.object({
  documentId: z.string(),
  name: z.string(),
  memo: z.object({
    text: z.string(),
    revision: z.number().int().positive(),
    maxLength: z.number().int().positive(),
  }),
});

const pageSchema = z.object({
  memos: z.array(itemSchema),
  nextCursor: z.string().nullable(),
  maximum: z.number().int().positive(),
});

const savedSchema = z.object({ saved: z.number().int().positive() });

export type EditableEvidenceMemo = z.infer<typeof itemSchema>;

const url = (householdId: string) => `/purchases/evidence-memos/${encodeURIComponent(householdId)}`;

export async function readEditableEvidenceMemos(
  householdId: string,
  search: string,
  after: string | null,
  signal: AbortSignal,
) {
  const query = new URLSearchParams();
  if (search) query.set("search", search);
  if (after) query.set("after", after);
  const response = await fetch(`${url(householdId)}?${query}`, { credentials: "include", signal });
  if (!response.ok) throw new Error("編集できるメモを読み込めませんでした。");
  return pageSchema.parse(await response.json());
}

export async function writeEvidenceMemoBatch(
  householdId: string,
  updates: { documentId: string; expectedRevision: number; text: string }[],
) {
  const response = await fetch(url(householdId), {
    method: "PUT",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(updates),
  });
  if (response.status === 409 || response.status === 404) return { kind: "conflict" as const };
  if (response.status === 413)
    throw new Error("メモのデータ量が多すぎます。分けて保存してください。");
  if (response.status === 400) throw new Error("メモが空欄か文字数の上限を超えています。");
  if (!response.ok) throw new Error("メモを保存できませんでした。再試行してください。");
  const result = savedSchema.parse(await response.json());
  return { kind: "saved" as const, count: result.saved };
}
