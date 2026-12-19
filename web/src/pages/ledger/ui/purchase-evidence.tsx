import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import type {
  Household,
  Purchase,
  PurchaseEvidenceMemo,
  PurchaseEvidenceRationale,
} from "../../../shared/api";
import type { PurchaseEvidence as PurchaseEvidenceEntry } from "../api/purchase-evidence";

import { EvidenceMemoEditor, updateEvidenceMemo } from "../../../features/evidence-memo";
import { householdMemberId } from "../../../shared/api";
import { isRecord } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { readPurchaseEvidence, updateEvidenceRationale } from "../api/purchase-evidence";

const reasonLimit = 2_000;

const sourceLabels: Record<string, string> = {
  receipt: "レシート",
  order: "注文履歴",
  email: "メール",
  card: "カード明細",
  bank: "銀行明細",
  user_report: "本人申告",
};

const inlineLabels = {
  text: "メモ",
  url: "参照先",
  external_reference: "外部参照",
  personal_statement: "本人申告",
} as const;

// 同じ画像が品目別に参照される場合も、画像自体は一度だけ表示する。
function groupByDocument(evidence: readonly PurchaseEvidenceEntry[]) {
  const groups = new Map<string, PurchaseEvidenceEntry[]>();
  for (const entry of evidence) {
    const previous = groups.get(entry.documentId);
    if (previous) previous.push(entry);
    else groups.set(entry.documentId, [entry]);
  }
  return groups;
}

export function PurchaseEvidence({
  purchase,
  members,
  evidence,
  error,
  highlightedItemId,
  onHighlightItem,
  memoEditingId,
  onMemoEditingChange,
  onMemoSaved,
  onRationaleSaved,
}: {
  purchase: Purchase;
  members: Household["members"];
  evidence: PurchaseEvidenceEntry[];
  error: string;
  highlightedItemId: string | null;
  onHighlightItem: (itemId: string | null) => void;
  memoEditingId: string | null;
  onMemoEditingChange: (id: string | null) => void;
  onMemoSaved: (id: string, memo: PurchaseEvidenceMemo) => void;
  onRationaleSaved: (id: string, rationale: PurchaseEvidenceRationale) => void;
}) {
  if (evidence.length === 0 && !error) return null;

  const itemNames = new Map(purchase.items.map(({ id, name }) => [id, name]));

  return (
    <section className="ledger-evidence" aria-label="メモ・添付">
      <h3>メモ・添付</h3>
      {error && <InlineError message={error} />}
      {[...groupByDocument(evidence)].map(([documentId, entries]) => {
        const entry = entries[0];
        if (!entry) return null;
        const inline = entry.inline;
        const source = sourceLabels[entry.sourceKind] ?? "添付";
        const title = entry.filename || source;
        const contentUrl = `/documents/${encodeURIComponent(documentId)}/content`;
        const image = entry.mimeType.startsWith("image/");
        const pdf = entry.mimeType === "application/pdf";
        const plainText = entry.mimeType.split(";")[0] === "text/plain";
        const itemNamesForDocument = [
          ...new Set(entries.flatMap(({ itemId }) => (itemId ? [itemNames.get(itemId)] : []))),
        ].filter(Boolean);
        const file = !inline && !entry.memo;
        return (
          <article className="ledger-evidence-entry" key={documentId}>
            {entry.memo ? (
              <EvidenceMemoEditor
                write={(request) => updateEvidenceMemo(documentId, request)}
                label={inline ? inlineLabels[inline.kind] : "メモ"}
                memo={entry.memo}
                disabled={memoEditingId !== null && memoEditingId !== `memo:${documentId}`}
                editing={memoEditingId === `memo:${documentId}`}
                onEditingChange={(editing) =>
                  onMemoEditingChange(editing ? `memo:${documentId}` : null)
                }
                onSaved={async (memo) => onMemoSaved(documentId, memo)}
                readLatest={async () =>
                  (await readPurchaseEvidence(purchase.id)).find(
                    (candidate) => candidate.documentId === documentId,
                  )?.memo ?? null
                }
              >
                <EvidenceText
                  label={inline ? inlineLabels[inline.kind] : "メモ"}
                  text={entry.memo.text}
                />
              </EvidenceMemoEditor>
            ) : inline ? (
              <EvidenceText label={inlineLabels[inline.kind]} text={inline.text} />
            ) : null}
            {file && (
              <div className="ledger-attachment">
                <div className="ledger-attachment-title">
                  <strong>{source}</strong>
                  {title !== source && <span>{title}</span>}
                </div>
                {image || pdf ? (
                  <details
                    className="ledger-evidence-preview"
                    open={
                      Boolean(
                        highlightedItemId &&
                        entries.some(({ itemId }) => itemId === highlightedItemId),
                      ) || undefined
                    }
                  >
                    <summary>プレビュー</summary>
                    {image ? (
                      <div className="evidence-image-stage">
                        <img src={contentUrl} alt={title} loading="lazy" />
                        {entries.map(({ itemId, region }) =>
                          itemId && region ? (
                            <button
                              type="button"
                              className={`evidence-region ${highlightedItemId === itemId ? "evidence-region-selected" : ""}`}
                              key={`${itemId}-${region.page}-${region.top}-${region.left}`}
                              style={{
                                top: `${region.top * 100}%`,
                                left: `${region.left * 100}%`,
                                width: `${(region.right - region.left) * 100}%`,
                                height: `${(region.bottom - region.top) * 100}%`,
                              }}
                              aria-label={`${itemNames.get(itemId) ?? "品目"}の位置`}
                              onClick={() => onHighlightItem(itemId)}
                            />
                          ) : null,
                        )}
                      </div>
                    ) : (
                      <iframe
                        className="evidence-pdf-preview"
                        title={title}
                        src={contentUrl}
                        sandbox="allow-same-origin"
                        loading="lazy"
                      />
                    )}
                  </details>
                ) : null}
                {plainText ? (
                  <SavedText url={contentUrl} />
                ) : (
                  <a className="text-button" href={contentUrl} download={title}>
                    ダウンロード
                  </a>
                )}
              </div>
            )}
            {itemNamesForDocument.length > 0 && (
              <small className="ledger-evidence-meta">{itemNamesForDocument.join("、")}</small>
            )}
            <LinkNotes
              entries={entries}
              members={members}
              itemNames={itemNames}
              purchaseId={purchase.id}
              editingId={memoEditingId}
              onEditingChange={onMemoEditingChange}
              onSaved={onRationaleSaved}
            />
          </article>
        );
      })}
    </section>
  );
}

function SavedText({ url }: { url: string }) {
  const [open, setOpen] = useState(false);
  const original = useQuery({
    queryKey: ["ledger-attachment-text", url],
    enabled: open,
    gcTime: 0,
    retry: false,
    queryFn: async ({ signal }) => {
      const response = await fetch(url, { signal, credentials: "include", cache: "no-store" });
      if (!response.ok || !response.headers.get("content-type")?.startsWith("text/plain")) {
        throw new Error("保存元のテキストを表示できません");
      }
      const text = await response.text();
      return text.length > 16_000 ? `${text.slice(0, 16_000)}…` : text;
    },
  });
  return (
    <details
      className="ledger-evidence-copy"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>保存元のテキスト</summary>
      {open &&
        (original.isError ? (
          <InlineError message={original.error.message} />
        ) : (
          <p>{original.data ?? "読み込み中…"}</p>
        ))}
    </details>
  );
}

function LinkNotes({
  entries,
  members,
  itemNames,
  purchaseId,
  editingId,
  onEditingChange,
  onSaved,
}: {
  entries: readonly PurchaseEvidenceEntry[];
  members: Household["members"];
  itemNames: ReadonlyMap<string, string>;
  purchaseId: string;
  editingId: string | null;
  onEditingChange: (id: string | null) => void;
  onSaved: (id: string, rationale: PurchaseEvidenceRationale) => void;
}) {
  const notes = new Map<
    string,
    { label: string; text: string; revision?: number; payment: string; linkId?: string }
  >();
  for (const entry of entries) {
    const { itemId, observation, rationale, linkId } = entry;
    const facts = isRecord(observation) ? observation : {};
    const text =
      rationale?.text ??
      (rationale === undefined && typeof facts.rationale === "string" ? facts.rationale : "");
    const hint = isRecord(facts.paymentIdentifier) ? facts.paymentIdentifier : null;
    const userId = hint?.usedByMemberId;
    const userName =
      typeof userId === "string"
        ? members.find(({ id }) => id === householdMemberId(userId))?.displayName
        : undefined;
    const payment =
      typeof hint?.label === "string"
        ? [hint.label, userName && `利用者 ${userName}`].filter(Boolean).join(" · ")
        : "";
    const revision = rationale?.revision;
    if (!text && !payment && revision === undefined) continue;
    const target = itemId ? (itemNames.get(itemId) ?? "") : "";
    const label = target ? `${target}の関連付けの理由` : "関連付けの理由";
    notes.set(linkId ?? JSON.stringify([target, text, payment]), {
      label,
      text,
      revision,
      payment,
      linkId,
    });
  }
  return [...notes].map(([key, { label, text, revision, payment, linkId }]) => {
    const editKey = `link:${linkId}`;
    const copy = text ? <EvidenceText label={label} text={text} /> : null;
    return (
      <div className="ledger-evidence-note" key={key}>
        {linkId && revision !== undefined ? (
          <EvidenceMemoEditor
            label={label}
            allowEmpty
            editLabel={text ? "理由を編集" : "理由を追加"}
            saveLabel="理由を保存"
            memo={{ text, revision, maxLength: reasonLimit, editable: true }}
            editing={editingId === editKey}
            disabled={editingId !== null && editingId !== editKey}
            onEditingChange={(editing) => onEditingChange(editing ? editKey : null)}
            write={async (input) => {
              const result = await updateEvidenceRationale(purchaseId, linkId, input);
              return { ...result, maxLength: reasonLimit, editable: true };
            }}
            onSaved={async (saved) => onSaved(linkId, saved)}
            readLatest={async () => {
              const entry = (await readPurchaseEvidence(purchaseId)).find(
                (candidate) => candidate.linkId === linkId,
              );
              return entry?.rationale
                ? { ...entry.rationale, maxLength: reasonLimit, editable: true }
                : null;
            }}
          >
            {copy}
          </EvidenceMemoEditor>
        ) : (
          copy
        )}
        {payment && <small className="ledger-evidence-meta">{payment}</small>}
      </div>
    );
  });
}

function EvidenceText({ label, text }: { label: string; text: string }) {
  return text.length > 320 ? (
    <details className="ledger-evidence-copy">
      <summary>{label}</summary>
      <p>{text}</p>
    </details>
  ) : (
    <div className="ledger-evidence-copy">
      <strong>{label}</strong>
      <p>{text}</p>
    </div>
  );
}
