import { ApiError, isPurchaseEvidenceMemo } from "../../../shared/api";

export async function updateEvidenceMemo(
  documentId: string,
  input: { text: string; expectedRevision: number },
) {
  const response = await fetch(`/documents/${encodeURIComponent(documentId)}/memo`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    credentials: "include",
    body: JSON.stringify(input),
  });
  if (!response.ok) {
    if (response.status === 403) {
      throw new ApiError("ページを開き直してから保存してください", "MEMO_ORIGIN_REJECTED", 403);
    }
    const message =
      response.status === 400
        ? "根拠メモの文字数や空欄を確認してください"
        : "根拠メモを保存できませんでした";
    throw new ApiError(message, undefined, response.status);
  }
  const payload: unknown = await response.json();
  if (!isPurchaseEvidenceMemo(payload)) throw new Error("根拠メモを取得できませんでした");
  return payload;
}
