import type { Purchase, PurchaseEvidence, PurchaseEvidenceMemo } from "../../../shared/api";

import { EvidenceMemoEditor, updateEvidenceMemo } from "../../../features/evidence-memo";
import { isRecord } from "../../../shared/lib";

const inlineLabel = {
  text: "メモ",
  url: "URL",
  external_reference: "外部参照",
  personal_statement: "本人申告",
} as const;

function inference({ observation, rationale }: PurchaseEvidence) {
  const facts = isRecord(observation) ? observation : {};
  const text =
    rationale?.text ??
    (rationale === undefined && facts.origin === "mcp" && typeof facts.rationale === "string"
      ? facts.rationale
      : "");
  if (!text) return null;
  const confidence = facts.confidence;
  const label =
    confidence === "high"
      ? "推定(高)"
      : confidence === "medium"
        ? "推定(中)"
        : confidence === "low"
          ? "推定(低)"
          : facts.origin === "mcp"
            ? "推定"
            : "関連付けの理由";
  return { label, text };
}

export function ReviewEvidence({
  entries,
  items,
  memoActions,
}: {
  entries: readonly PurchaseEvidence[];
  items: Purchase["items"];
  memoActions: {
    editingId: string | null;
    disabled: boolean;
    onEditingChange: (id: string | null) => void;
    onSaved: (id: string, memo: PurchaseEvidenceMemo) => Promise<void>;
    readLatest: (id: string) => Promise<PurchaseEvidenceMemo | null>;
  };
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
    const memo =
      inline?.kind === "text" || inline?.kind === "personal_statement" ? first.memo : null;
    const label = inline ? inlineLabel[inline.kind] : "メモ";
    const title = filename || `添付 ${index + 1}`;
    const content = `/documents/${encodeURIComponent(id)}/content`;
    const targets = [...new Set(links.map(({ itemId }) => targetName(itemId)))];
    const reasons = new Map(
      links.flatMap((entry) => {
        const { itemId } = entry;
        const reason = inference(entry);
        if (!reason) return [];
        const reasonLabel =
          targets.length > 1 ? `${targetName(itemId)}: ${reason.label}` : reason.label;
        return [
          [JSON.stringify([itemId, reason]), { label: reasonLabel, text: reason.text }] as const,
        ];
      }),
    );
    return (
      <article className="review-evidence" key={id}>
        {memo ? (
          <EvidenceMemoEditor
            write={(request) => updateEvidenceMemo(id, request)}
            label={label}
            memo={memo}
            editing={memoActions.editingId === id}
            disabled={
              memoActions.disabled ||
              (memoActions.editingId !== null && memoActions.editingId !== id)
            }
            onEditingChange={(editing) => memoActions.onEditingChange(editing ? id : null)}
            onSaved={(saved) => memoActions.onSaved(id, saved)}
            readLatest={() => memoActions.readLatest(id)}
          >
            <EvidenceText label={label} text={memo.text} collapsed />
          </EvidenceMemoEditor>
        ) : inline ? (
          <EvidenceText label={label} text={inline.text} />
        ) : (
          <a
            className={mimeType.startsWith("image/") ? "review-attachment-preview" : undefined}
            href={content}
            target="_blank"
            rel="noreferrer"
            aria-label={`${title}を別タブで開く`}
          >
            {mimeType.startsWith("image/") && <img alt="" src={content} />}
            <span>{title}</span>
          </a>
        )}
        {(targets.length !== 1 || targets[0] !== "取引全体") && (
          <p className="review-evidence-target">{targets.join("、")}</p>
        )}
        {[...reasons].map(([key, reason]) => (
          <EvidenceText key={key} {...reason} />
        ))}
      </article>
    );
  });
}

function EvidenceText({
  label,
  text,
  collapsed = false,
}: {
  label: string;
  text: string;
  collapsed?: boolean;
}) {
  return collapsed || text.length > 320 ? (
    <details className="review-evidence-copy">
      <summary>{label}</summary>
      <p>{text}</p>
    </details>
  ) : (
    <div className="review-evidence-copy">
      <strong>{label}</strong>
      <p>{text}</p>
    </div>
  );
}
