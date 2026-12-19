export const inlineEvidenceKinds = [
  "text",
  "url",
  "external_reference",
  "personal_statement",
] as const;

export type PurchaseEvidence = {
  documentId: string;
  itemId?: string | null;
  sourceKind: string;
  mimeType: string;
  filename?: string;
  inline?: { kind: (typeof inlineEvidenceKinds)[number]; text: string } | null;
  observation?: unknown;
  region?: { page: number; top: number; left: number; bottom: number; right: number } | null;
};
