import type { Purchase, PurchaseEvidence } from "../../../shared/api";

const inlineLabel = {
  text: "メモ",
  url: "URL",
  external_reference: "外部参照",
  personal_statement: "本人申告",
} as const;

function inference(observation: unknown) {
  if (
    typeof observation !== "object" ||
    observation === null ||
    !("origin" in observation) ||
    observation.origin !== "mcp" ||
    !("rationale" in observation) ||
    typeof observation.rationale !== "string"
  )
    return null;

  const confidence = "confidence" in observation ? observation.confidence : null;
  const label =
    confidence === "high"
      ? "推定(高)"
      : confidence === "medium"
        ? "推定(中)"
        : confidence === "low"
          ? "推定(低)"
          : "推定";
  return { label, text: observation.rationale };
}

export function ReviewEvidence({
  entries,
  items,
}: {
  entries: readonly PurchaseEvidence[];
  items: Purchase["items"];
}) {
  const documents = new Map<string, PurchaseEvidence[]>();
  for (const entry of entries) {
    const links = documents.get(entry.documentId);
    if (links) links.push(entry);
    else documents.set(entry.documentId, [entry]);
  }
  const names = new Map(items.map(({ id, name }) => [id, name]));
  const targetName = (itemId?: string | null) =>
    itemId ? (names.get(itemId) ?? "品目") : "取引全体";
  return [...documents].map(([id, links], index) => {
    const first = links[0];
    if (!first) return null;
    const { filename, inline, mimeType } = first;
    const title = filename || `添付 ${index + 1}`;
    const content = `/documents/${encodeURIComponent(id)}/content`;
    const targets = [...new Set(links.map(({ itemId }) => targetName(itemId)))];
    const reasons = new Map(
      links.flatMap(({ itemId, observation }) => {
        const reason = inference(observation);
        if (!reason) return [];
        const label = targets.length > 1 ? `${targetName(itemId)}: ${reason.label}` : reason.label;
        return [[JSON.stringify([itemId, reason]), { label, text: reason.text }] as const];
      }),
    );
    return (
      <article className="review-evidence" key={id}>
        {inline ? (
          <EvidenceText label={inlineLabel[inline.kind]} text={inline.text} />
        ) : (
          <>
            <a href={content} target="_blank" rel="noreferrer">
              {title}を開く
            </a>
            {mimeType.startsWith("image/") && (
              <div className="review-attachment-preview">
                <img alt={title} src={content} />
              </div>
            )}
          </>
        )}
        <p className="review-evidence-target">{targets.join("、")}</p>
        {[...reasons].map(([key, reason]) => (
          <EvidenceText key={key} {...reason} />
        ))}
      </article>
    );
  });
}

function EvidenceText({ label, text }: { label: string; text: string }) {
  return text.length > 320 ? (
    <details>
      <summary>{label}</summary>
      <p>{text}</p>
    </details>
  ) : (
    <div>
      <strong>{label}</strong>
      <p>{text}</p>
    </div>
  );
}
