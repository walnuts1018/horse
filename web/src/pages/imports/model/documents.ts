const documentSourceLabels = {
  receipt: "レシート",
  order: "注文履歴",
  email: "メール",
  card: "カード明細",
  bank: "銀行明細",
} as const;

export const documentSourceKinds = Object.keys(documentSourceLabels);
export const sourceKindLabel = (kind: string) =>
  Object.hasOwn(documentSourceLabels, kind)
    ? documentSourceLabels[kind as keyof typeof documentSourceLabels]
    : "証憑";

export function defaultUploadSourceKind(file: File): "card" | "email" | "receipt" {
  if (file.type === "text/csv" || /\.csv$/i.test(file.name)) return "card";
  if (file.type === "message/rfc822" || /\.eml$/i.test(file.name)) return "email";
  return "receipt";
}

export type DocumentFilters = {
  store: string;
  from: string;
  to: string;
  sourceKind: string;
  confirmed: string;
};

export function parseDocumentFilters(search: Record<string, unknown>): DocumentFilters {
  const sourceKind = typeof search.sourceKind === "string" ? search.sourceKind : "";
  const confirmed = typeof search.confirmed === "string" ? search.confirmed : "";
  return {
    store: typeof search.store === "string" ? search.store : "",
    from: typeof search.from === "string" ? search.from : "",
    to: typeof search.to === "string" ? search.to : "",
    sourceKind: Object.hasOwn(documentSourceLabels, sourceKind) ? sourceKind : "",
    confirmed: confirmed === "true" || confirmed === "false" ? confirmed : "",
  };
}

export function serializeDocumentFilters(filters: DocumentFilters): Partial<DocumentFilters> {
  return {
    ...(filters.store ? { store: filters.store } : {}),
    ...(filters.from ? { from: filters.from } : {}),
    ...(filters.to ? { to: filters.to } : {}),
    ...(filters.sourceKind ? { sourceKind: filters.sourceKind } : {}),
    ...(filters.confirmed ? { confirmed: filters.confirmed } : {}),
  };
}
export const isSupportedFile = (file: File) =>
  /\.(jpe?g|png|webp|pdf|csv|eml)$/i.test(file.name) ||
  [
    "image/jpeg",
    "image/png",
    "image/webp",
    "application/pdf",
    "text/csv",
    "message/rfc822",
  ].includes(file.type);
