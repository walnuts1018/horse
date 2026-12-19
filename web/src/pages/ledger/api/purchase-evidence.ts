import {
  ApiError,
  inlineEvidenceKinds,
  isPurchaseEvidenceMemo,
  isPurchaseEvidenceRationale,
  type PurchaseEvidence,
} from "../../../shared/api";

export type { PurchaseEvidence } from "../../../shared/api";

export async function readPurchaseEvidence(
  purchaseId: string,
  signal?: AbortSignal,
): Promise<PurchaseEvidence[]> {
  const response = await fetch(`/purchases/${encodeURIComponent(purchaseId)}/evidence`, {
    credentials: "include",
    cache: "no-store",
    signal,
  });
  if (!response.ok) throw new Error(`添付を取得できませんでした (${response.status})`);
  const payload: unknown = await response.json();
  if (
    payload === null ||
    typeof payload !== "object" ||
    !("evidence" in payload) ||
    !Array.isArray(payload.evidence) ||
    !payload.evidence.every(isPurchaseEvidence)
  )
    throw new Error("添付の形式が正しくありません");
  return payload.evidence;
}

function isPurchaseEvidence(value: unknown): value is PurchaseEvidence {
  return (
    value !== null &&
    typeof value === "object" &&
    "documentId" in value &&
    typeof value.documentId === "string" &&
    "sourceKind" in value &&
    typeof value.sourceKind === "string" &&
    "mimeType" in value &&
    typeof value.mimeType === "string" &&
    (!("filename" in value) || typeof value.filename === "string") &&
    (!("inline" in value) || value.inline === null || isInlineEvidence(value.inline)) &&
    (!("linkId" in value) || typeof value.linkId === "string") &&
    (!("rationale" in value) ||
      value.rationale === null ||
      isPurchaseEvidenceRationale(value.rationale)) &&
    (!("memo" in value) || value.memo === null || isPurchaseEvidenceMemo(value.memo)) &&
    (!("itemId" in value) || value.itemId === null || typeof value.itemId === "string") &&
    (!("region" in value) || value.region === null || isRegion(value.region))
  );
}

function isInlineEvidence(value: unknown): value is NonNullable<PurchaseEvidence["inline"]> {
  return (
    value !== null &&
    typeof value === "object" &&
    "kind" in value &&
    inlineEvidenceKinds.some((kind) => kind === value.kind) &&
    "text" in value &&
    typeof value.text === "string"
  );
}

function isRegion(value: unknown): value is NonNullable<PurchaseEvidence["region"]> {
  return (
    value !== null &&
    typeof value === "object" &&
    "page" in value &&
    typeof value.page === "number" &&
    "top" in value &&
    typeof value.top === "number" &&
    "left" in value &&
    typeof value.left === "number" &&
    "bottom" in value &&
    typeof value.bottom === "number" &&
    "right" in value &&
    typeof value.right === "number"
  );
}

export async function updateEvidenceRationale(
  purchaseId: string,
  linkId: string,
  input: { text: string; expectedRevision: number },
) {
  const url = `/purchases/${encodeURIComponent(purchaseId)}/evidence/${encodeURIComponent(linkId)}/rationale`;
  const response = await fetch(url, {
    method: "PUT",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  if (!response.ok) {
    const message =
      response.status === 400
        ? "関連付けの理由の文字数と入力内容を確認してください"
        : "関連付けの理由を保存できませんでした";
    throw new ApiError(message, undefined, response.status);
  }
  const payload: unknown = await response.json();
  if (!isPurchaseEvidenceRationale(payload)) throw new Error("保存した理由を取得できませんでした");
  return payload;
}
