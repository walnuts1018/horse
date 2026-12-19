export const inlineEvidenceKinds = [
  "text",
  "url",
  "external_reference",
  "personal_statement",
] as const;

export type PurchaseEvidenceMemo = {
  text: string;
  revision: number;
  editable: boolean;
  maxLength: number;
};

export function isPurchaseEvidenceMemo(value: unknown): value is PurchaseEvidenceMemo {
  return (
    value !== null &&
    typeof value === "object" &&
    "text" in value &&
    typeof value.text === "string" &&
    "revision" in value &&
    typeof value.revision === "number" &&
    Number.isSafeInteger(value.revision) &&
    value.revision >= 1 &&
    "editable" in value &&
    typeof value.editable === "boolean" &&
    "maxLength" in value &&
    typeof value.maxLength === "number" &&
    Number.isSafeInteger(value.maxLength) &&
    value.maxLength > 0
  );
}

export type PurchaseEvidenceRationale = {
  text: string;
  revision: number;
};

export function isPurchaseEvidenceRationale(value: unknown): value is PurchaseEvidenceRationale {
  return (
    typeof value === "object" &&
    value !== null &&
    "text" in value &&
    typeof value.text === "string" &&
    "revision" in value &&
    typeof value.revision === "number" &&
    Number.isInteger(value.revision) &&
    value.revision >= 0
  );
}

export type PurchaseEvidence = {
  linkId?: string;
  rationale?: PurchaseEvidenceRationale | null;
  documentId: string;
  itemId?: string | null;
  sourceKind: string;
  mimeType: string;
  filename?: string;
  inline?: { kind: (typeof inlineEvidenceKinds)[number]; text: string } | null;
  memo?: PurchaseEvidenceMemo | null;
  observation?: unknown;
  region?: { page: number; top: number; left: number; bottom: number; right: number } | null;
};
