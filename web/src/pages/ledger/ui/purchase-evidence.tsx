import { Dialog } from "@base-ui/react/dialog";
import { useQuery } from "@tanstack/react-query";
import { Paperclip, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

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
import { PurchaseMemo } from "./purchase-memo";
import { ReceiptImages, isReceiptImage } from "./receipt-images";

import styles from "./purchase-evidence.module.css";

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
  onRetry,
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
  onRetry?: () => void;
  highlightedItemId: string | null;
  onHighlightItem: (itemId: string | null) => void;
  memoEditingId: string | null;
  onMemoEditingChange: (id: string | null) => void;
  onMemoSaved: (id: string, memo: PurchaseEvidenceMemo) => void;
  onRationaleSaved: (id: string, rationale: PurchaseEvidenceRationale) => void;
}) {
  const [memoOpen, setMemoOpen] = useState(false);
  const openRef = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const dialogTitle = useRef<HTMLHeadingElement>(null);
  const editingHint = useId();
  useEffect(
    () => () => {
      openRef.current = false;
    },
    [],
  );

  const itemNames = new Map(purchase.items.map(({ id, name }) => [id, name]));
  const documents = [...groupByDocument(evidence)].flatMap(([documentId, entries]) => {
    const entry = entries.at(0);
    return entry
      ? [
          {
            documentId,
            entry,
            entries,
            note: Boolean(
              entry.memo ||
              entry.inline?.kind === "text" ||
              entry.inline?.kind === "personal_statement",
            ),
            notes: collectLinkNotes(entries, members, itemNames),
          },
        ]
      : [];
  });
  const memoGroups = documents.filter(
    ({ note, entry, notes }) =>
      (note && Boolean(entry.memo?.editable || entry.memo?.text || entry.inline?.text)) ||
      notes.some(hasLinkReason),
  );
  const editing = memoEditingId !== null;
  const changeEditing = (id: string | null) => {
    if (openRef.current) onMemoEditingChange(id);
  };

  return (
    <section className="ledger-evidence" aria-label="メモ・添付">
      <div className={styles.toolbar}>
        <h3>メモ・添付</h3>
        <div className={styles.tools}>
          <ReceiptImages
            images={documents.flatMap(({ entry, entries }) =>
              isReceiptImage(entry) ? [{ entry, entries }] : [],
            )}
            itemNames={itemNames}
            highlightedItemId={highlightedItemId}
            onHighlightItem={onHighlightItem}
          />
          <PurchaseMemo
            purchaseId={purchase.id}
            editingId={memoEditingId}
            onEditingChange={onMemoEditingChange}
          />
          {memoGroups.length > 0 && (
            <Dialog.Root
              open={memoOpen}
              disablePointerDismissal={editing}
              onOpenChange={(open) => {
                if (!open && editing) return;
                openRef.current = open;
                setMemoOpen(open);
              }}
            >
              <Dialog.Trigger
                ref={trigger}
                className={`text-button ${styles.trigger}`}
                type="button"
              >
                <Paperclip size={16} aria-hidden="true" />
                資料の詳細
                <span>{memoGroups.length}件</span>
              </Dialog.Trigger>
              <Dialog.Portal>
                <Dialog.Backdrop className="dialog-backdrop" />
                <Dialog.Popup
                  className={`dialog-popup ${styles.popup}`}
                  initialFocus={dialogTitle}
                  finalFocus={trigger}
                >
                  <header className={styles.dialogHeader}>
                    <Dialog.Title ref={dialogTitle} tabIndex={-1}>
                      資料の詳細
                    </Dialog.Title>
                    <Dialog.Close
                      className="icon-button"
                      aria-label="閉じる"
                      aria-describedby={editing ? editingHint : undefined}
                      disabled={editing}
                    >
                      <X size={18} aria-hidden="true" />
                    </Dialog.Close>
                  </header>
                  {editing && (
                    <small id={editingHint}>編集を保存するか、キャンセルすると閉じられます。</small>
                  )}
                  <div className={styles.notes}>
                    {memoOpen &&
                      memoGroups.map(({ documentId, entry, note, notes }) => {
                        const { inline } = entry;
                        return (
                          <article className="ledger-evidence-entry" key={documentId}>
                            {entry.memo ? (
                              <EvidenceMemoEditor
                                write={(request) => updateEvidenceMemo(documentId, request)}
                                label="資料のメモ"
                                editLabel="資料のメモを編集"
                                saveLabel="資料のメモを保存"
                                memo={entry.memo}
                                disabled={
                                  memoEditingId !== null && memoEditingId !== `memo:${documentId}`
                                }
                                editing={memoEditingId === `memo:${documentId}`}
                                onEditingChange={(active) =>
                                  changeEditing(active ? `memo:${documentId}` : null)
                                }
                                onSaved={async (memo) => onMemoSaved(documentId, memo)}
                                readLatest={async () =>
                                  (await readPurchaseEvidence(purchase.id)).find(
                                    (candidate) => candidate.documentId === documentId,
                                  )?.memo ?? null
                                }
                              >
                                <EvidenceText
                                  label={
                                    inline?.kind === "personal_statement"
                                      ? "本人申告のメモ"
                                      : "資料のメモ"
                                  }
                                  text={entry.memo.text}
                                />
                              </EvidenceMemoEditor>
                            ) : inline && note ? (
                              <EvidenceText label={inlineLabels[inline.kind]} text={inline.text} />
                            ) : (
                              <strong>
                                {entry.filename || sourceLabels[entry.sourceKind] || "添付"}
                              </strong>
                            )}
                            <LinkNotes
                              notes={notes}
                              purchaseId={purchase.id}
                              editingId={memoEditingId}
                              onEditingChange={changeEditing}
                              onSaved={onRationaleSaved}
                            />
                          </article>
                        );
                      })}
                  </div>
                </Dialog.Popup>
              </Dialog.Portal>
            </Dialog.Root>
          )}
        </div>
      </div>
      {error && (
        <>
          <InlineError message={error} />
          {onRetry && (
            <button className="text-button" type="button" onClick={onRetry}>
              資料の取得を再試行
            </button>
          )}
        </>
      )}
      {documents.map(({ documentId, entry, entries, note, notes }) => {
        if (note || isReceiptImage(entry)) return null;
        const inline = entry.inline;
        const source = sourceLabels[entry.sourceKind] ?? "添付";
        const title = entry.filename || source;
        const contentUrl = `/documents/${encodeURIComponent(documentId)}/content`;
        const pdf = entry.mimeType === "application/pdf";
        const plainText = entry.mimeType.split(";")[0] === "text/plain";
        const itemNamesForDocument = [
          ...new Set(entries.flatMap(({ itemId }) => (itemId ? [itemNames.get(itemId)] : []))),
        ].filter(Boolean);
        return (
          <article className="ledger-evidence-entry" key={documentId}>
            {inline ? (
              <details className="ledger-evidence-copy">
                <summary>{inlineLabels[inline.kind]}</summary>
                <p>{inline.text}</p>
              </details>
            ) : (
              <div className="ledger-attachment">
                <div className="ledger-attachment-title">
                  <strong>{title}</strong>
                  {title !== source && <span>{source}</span>}
                </div>
                {pdf ? (
                  <details className="ledger-evidence-preview">
                    <summary>PDFを表示</summary>
                    <iframe
                      className="evidence-pdf-preview"
                      title={title}
                      src={contentUrl}
                      sandbox="allow-same-origin"
                      loading="lazy"
                    />
                  </details>
                ) : null}
                {plainText ? (
                  <SavedText url={contentUrl} />
                ) : (
                  <a
                    className="text-button"
                    href={contentUrl}
                    download={title}
                    aria-label={`${title}をダウンロード`}
                  >
                    ダウンロード
                  </a>
                )}
              </div>
            )}
            {itemNamesForDocument.length > 0 && (
              <small className="ledger-evidence-meta">{itemNamesForDocument.join("、")}</small>
            )}
            {[...new Set(notes.flatMap(({ payment }) => (payment ? [payment] : [])))].map(
              (payment) => (
                <small key={payment} className="ledger-evidence-meta">
                  {payment}
                </small>
              ),
            )}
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
          <>
            <InlineError message={original.error.message} />
            <button className="text-button" type="button" onClick={() => void original.refetch()}>
              再試行
            </button>
          </>
        ) : (
          <p>{original.data ?? "読み込み中…"}</p>
        ))}
    </details>
  );
}

type LinkNote = {
  key: string;
  label: string;
  text: string;
  revision?: number;
  payment: string;
  linkId?: string;
};

function collectLinkNotes(
  entries: readonly PurchaseEvidenceEntry[],
  members: Household["members"],
  itemNames: ReadonlyMap<string, string>,
) {
  const notes = new Map<string, LinkNote>();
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
    const key = linkId ?? JSON.stringify([target, text, payment]);
    notes.set(key, {
      key,
      label,
      text,
      revision,
      payment,
      linkId,
    });
  }
  return [...notes.values()];
}

const hasLinkReason = ({ text, revision }: LinkNote) => Boolean(text) || revision !== undefined;

function LinkNotes({
  notes,
  purchaseId,
  editingId,
  onEditingChange,
  onSaved,
}: {
  notes: readonly LinkNote[];
  purchaseId: string;
  editingId: string | null;
  onEditingChange: (id: string | null) => void;
  onSaved: (id: string, rationale: PurchaseEvidenceRationale) => void;
}) {
  return notes.filter(hasLinkReason).map(({ key, label, text, revision, payment, linkId }) => {
    const editKey = `link:${linkId}`;
    const copy = text ? <EvidenceText label={label} text={text} /> : null;
    return (
      <div className="ledger-evidence-note" key={key}>
        {linkId && revision !== undefined ? (
          <EvidenceMemoEditor
            label={label}
            allowEmpty
            editLabel={text ? "関連付けの理由を編集" : "関連付けの理由を追加"}
            saveLabel="関連付けの理由を保存"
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
