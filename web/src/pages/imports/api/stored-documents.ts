import type { DocumentFilters } from "../model/documents";

import { isRecord } from "../../../shared/lib/guard";
import { deleteDocument, documentListURL } from "./document-http";

export type StoredDocumentReference = Readonly<{ id: string; name: string }>;

export type StoredDocument = StoredDocumentReference &
  Readonly<{
    householdId: string;
    mimeType: string;
    sourceKind: string;
    title: string;
    metadataRevision: number | null;
    sourceKindEditable: boolean;
    createdAt: string;
    isConfirmed: boolean;
    hasEvidence: boolean;
    attachments: StoredDocumentReference[];
    attachmentParent: StoredDocumentReference | null;
  }>;

function reference(value: unknown): StoredDocumentReference {
  const record = isRecord(value) ? value : undefined;
  if (!record || typeof record.id !== "string" || !record.id || typeof record.name !== "string") {
    throw new Error("証憑の参照を読み込めませんでした");
  }
  return { id: record.id, name: record.name };
}

export function parseStoredDocument(value: unknown): StoredDocument {
  const base = reference(value);
  const entry = isRecord(value) ? value : undefined;
  if (
    !entry ||
    typeof entry.householdId !== "string" ||
    typeof entry.mimeType !== "string" ||
    typeof entry.sourceKind !== "string" ||
    typeof entry.createdAt !== "string" ||
    typeof entry.hasEvidence !== "boolean" ||
    !Array.isArray(entry.confirmations) ||
    !Array.isArray(entry.attachments)
  ) {
    throw new Error("証憑の情報を読み込めませんでした");
  }
  return {
    ...base,
    householdId: entry.householdId,
    mimeType: entry.mimeType,
    sourceKind: entry.sourceKind,
    title: typeof entry.title === "string" ? entry.title : base.name,
    metadataRevision: typeof entry.metadataRevision === "number" ? entry.metadataRevision : null,
    sourceKindEditable: entry.sourceKindEditable === true,
    createdAt: entry.createdAt,
    isConfirmed: entry.confirmations.length > 0,
    hasEvidence: entry.hasEvidence,
    attachments: entry.attachments.map(reference),
    attachmentParent: entry.attachmentParent == null ? null : reference(entry.attachmentParent),
  };
}

export async function updateStoredDocumentMetadata(
  documentId: string,
  update: { expected_revision: number; title?: string; source_kind?: string },
) {
  const response = await fetch(`/documents/${encodeURIComponent(documentId)}/metadata`, {
    method: "PUT",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(update),
  });
  if (!response.ok) {
    const body: unknown = await response.json().catch(() => null);
    return {
      ok: false,
      conflict: response.status === 409,
      message:
        isRecord(body) && typeof body.message === "string"
          ? body.message
          : "添付の詳細を保存できませんでした。",
    } as const;
  }
  return { ok: true } as const;
}

export async function readStoredDocument(documentId: string, signal?: AbortSignal) {
  const response = await fetch(`/documents/${encodeURIComponent(documentId)}`, {
    credentials: "include",
    signal,
  });
  if (!response.ok) throw new Error(`証憑を取得できませんでした (${response.status})`);
  return parseStoredDocument(await response.json());
}

export async function readStoredDocuments(
  householdId: string,
  filters: DocumentFilters,
  cursor: string | undefined,
  signal?: AbortSignal,
) {
  const response = await fetch(documentListURL(householdId, filters, cursor), {
    credentials: "include",
    signal,
  });
  if (!response.ok) throw new Error(`証憑一覧を取得できませんでした (${response.status})`);
  const payload: unknown = await response.json();
  const body = isRecord(payload) ? payload : undefined;
  if (!Array.isArray(body?.documents)) throw new Error("証憑一覧を読み込めませんでした");
  return {
    documents: body.documents.map(parseStoredDocument),
    nextCursor: typeof body.nextCursor === "string" ? body.nextCursor : undefined,
  };
}

export async function uploadStoredDocument(householdId: string, file: File, sourceKind: string) {
  const body = new FormData();
  body.set("file", file);
  body.set("householdId", householdId);
  body.set("sourceKind", sourceKind);
  const response = await fetch("/documents", { body, method: "POST", credentials: "include" });
  if (!response.ok) throw new Error(`添付を登録できませんでした (${response.status})`);
  return storedDocumentResult(await response.json());
}

export type InlineEvidence =
  | { kind: "text" | "personal_statement"; text: string }
  | { kind: "url"; url: string }
  | { kind: "external_reference"; source: string; reference: string };

export async function registerInlineDocument(
  householdId: string,
  sourceKind: string,
  title: string,
  evidence: InlineEvidence,
) {
  const response = await fetch("/documents/inline", {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      householdId,
      ...(sourceKind && { sourceKind }),
      ...(title && { title }),
      evidence,
    }),
  });
  if (!response.ok) {
    throw new Error(
      response.status === 400 || response.status === 422
        ? "入力内容を確認してください"
        : `添付を登録できませんでした (${response.status})`,
    );
  }
  return storedDocumentResult(await response.json());
}

export async function attachStoredDocument(
  householdId: string,
  documentId: string,
  purchaseId: string,
  rationale: string,
) {
  const response = await fetch(`/purchases/${encodeURIComponent(purchaseId)}/evidence/attach`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ householdId, documentId, ...(rationale && { rationale }) }),
  });
  if (!response.ok) {
    throw new Error(
      response.status === 404
        ? "対象の添付または会計を開けません。選び直してください。"
        : `添付を関連付けられませんでした (${response.status})`,
    );
  }
  return storedDocumentResult(await response.json());
}

function storedDocumentResult(payload: unknown) {
  const result = isRecord(payload) ? payload : undefined;
  if (typeof result?.id !== "string" || !result.id) {
    throw new Error("登録された添付を開けませんでした");
  }
  return { id: result.id, duplicate: result.duplicate === true };
}

export const storedDocumentContentUrl = (id: string) =>
  `/documents/${encodeURIComponent(id)}/content`;

export async function readInlineDocument(id: string, signal: AbortSignal) {
  const response = await fetch(storedDocumentContentUrl(id), {
    credentials: "include",
    signal,
  });
  if (!response.ok) throw new Error("添付の内容を読み込めませんでした");
  return response.text();
}

export { deleteDocument as deleteStoredDocument };
