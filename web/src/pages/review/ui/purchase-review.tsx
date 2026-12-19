import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { purchaseOccurredAtLabel, useHouseholdPurchases } from "../../../entities/purchase";
import {
  makeIdempotencyKey,
  MutationUserError,
  type Household,
  type Purchase,
} from "../../../shared/api";
import { errorMessage, formatYen } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import { canConfirmPurchase, pendingPurchasesByAmount } from "../model/review-queue";
import { ReviewBatch } from "./review-batch";

import "./purchase-review.css";

type Decision = "CONFIRM" | "REJECT";
export type ReviewCommand = {
  purchaseId: string;
  expectedRevision: number;
  idempotencyKey: string;
  decision: Decision | "REOPEN";
};
type UndoReceipt = { purchase: Purchase; idempotencyKey: string };
type Reviewer = (command: ReviewCommand) => Promise<void>;
type EditorOptions = {
  purchase: Purchase;
  onDirty: () => void;
  onCancel: () => void;
  onSaved: () => void;
  linkedItems: Set<string>;
};
type Attachment = {
  documentId: string;
  itemId?: string | null;
  mimeType: string;
};

export function ReviewPage({ children, tabs }: { children: ReactNode; tabs: ReactNode }) {
  return (
    <section className="review-page">
      <header className="page-heading">
        <h1>確認</h1>
      </header>
      <nav className="review-tabs" aria-label="確認の種類">
        {tabs}
      </nav>
      {children}
    </section>
  );
}

export function PurchaseReviewQueue({
  household,
  onUnsavedChanges,
  readAttachments,
  renderEditor,
  review,
}: {
  household: Household;
  onUnsavedChanges: (value: boolean) => void;
  readAttachments: (purchaseId: string, signal?: AbortSignal) => Promise<readonly Attachment[]>;
  renderEditor: (props: EditorOptions) => ReactNode;
  review: Reviewer;
}) {
  const data = useHouseholdPurchases(household.id, 100, { reviewStatus: "PENDING", loadAll: true });
  return (
    <PurchaseReviewQueueView
      household={household}
      onUnsavedChanges={onUnsavedChanges}
      readAttachments={readAttachments}
      renderEditor={renderEditor}
      review={review}
      purchases={data.purchases}
      loading={data.hasNextPage}
      refresh={data.refresh}
      refreshError={data.moreError}
    />
  );
}

export function PurchaseReviewQueueView({
  household,
  onUnsavedChanges,
  readAttachments,
  renderEditor,
  review,
  purchases,
  loading,
  refresh,
  refreshError,
}: {
  household: Household;
  onUnsavedChanges: (value: boolean) => void;
  readAttachments: (purchaseId: string, signal?: AbortSignal) => Promise<readonly Attachment[]>;
  renderEditor: (props: EditorOptions) => ReactNode;
  review: Reviewer;
  purchases: readonly Purchase[];
  loading: boolean;
  refresh: () => void;
  refreshError: string;
}) {
  const [handled, setHandled] = useState<ReadonlySet<string>>(new Set());
  const [notice, setNotice] = useState("");
  const [undo, setUndo] = useState<UndoReceipt[]>([]);
  const [undoBusy, setUndoBusy] = useState(false);
  const [queueBusy, setQueueBusy] = useState(false);
  const [awaitingRevision, setAwaitingRevision] = useState<{ id: string; revision: number }>();
  const undoInFlight = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const [focusRequest, setFocusRequest] = useState(0);
  const pending = pendingPurchasesByAmount(purchases, handled);
  const next = pending.at(0);
  const [reviewed, setReviewed] = useState<Purchase>();
  const selected = reviewed && pending.find(({ id }) => id === reviewed.id);
  const [dirty, setDirty] = useState(false);
  const active = selected ?? (dirty ? (reviewed ?? next) : next);
  const awaitingSave =
    awaitingRevision !== undefined &&
    awaitingRevision.id === active?.id &&
    active.revision <= awaitingRevision.revision;
  useEffect(() => () => onUnsavedChanges(false), [onUnsavedChanges]);
  useEffect(() => {
    if (focusRequest > 0) heading.current?.focus();
  }, [focusRequest]);

  function reportDirty(value: boolean) {
    setDirty(value);
    onUnsavedChanges(value);
  }

  const markHandled = (rows: Purchase[], message: string) => {
    setNotice(message);
    setHandled((current) => new Set([...current, ...rows.map(({ id }) => id)]));
    setUndo((current) => [
      ...rows
        .filter(({ status }) => status === "DRAFT")
        .map((purchase) => ({ purchase, idempotencyKey: makeIdempotencyKey() })),
      ...current,
    ]);
    setReviewed(undefined);
    reportDirty(false);
    setFocusRequest((current) => current + 1);
    refresh();
  };

  async function reopen(receipt: UndoReceipt) {
    if (undoInFlight.current || queueBusy || dirty) return;
    undoInFlight.current = true;
    setUndoBusy(true);
    try {
      await review({
        purchaseId: receipt.purchase.id,
        expectedRevision: receipt.purchase.revision + 1,
        decision: "REOPEN",
        idempotencyKey: receipt.idempotencyKey,
      });
      setUndo((current) => current.filter((entry) => entry !== receipt));
      setHandled((current) => new Set([...current].filter((id) => id !== receipt.purchase.id)));
      setNotice("未確認に戻しました");
      refresh();
    } catch (error) {
      if (error instanceof MutationUserError && error.code === "CONFLICT") {
        setUndo((current) => current.filter((entry) => entry !== receipt));
        setNotice("取引が更新されたため、元に戻せません。");
      } else {
        setNotice(errorMessage(error));
      }
    } finally {
      undoInFlight.current = false;
      setUndoBusy(false);
    }
  }

  if (loading && !refreshError) return <output>取引を読み込んでいます…</output>;
  return (
    <>
      {refreshError && <InlineError message={refreshError} />}
      {refreshError && (
        <button className="button button-soft" type="button" onClick={refresh}>
          再読み込み
        </button>
      )}
      {notice && <output aria-live="polite">{notice}</output>}
      {undo.length > 0 && (
        <details>
          <summary>確認を取り消す ({undo.length}件)</summary>
          {undo.map((receipt) => (
            <div key={receipt.idempotencyKey} className="review-overview">
              <span>
                {receipt.purchase.merchant || "店名なし"} · {formatYen(receipt.purchase.totalYen)}
              </span>
              <button
                className="button button-soft"
                type="button"
                disabled={undoBusy || queueBusy || dirty}
                onClick={() => void reopen(receipt)}
              >
                未確認に戻す
              </button>
            </div>
          ))}
        </details>
      )}
      {!active ? (
        <h2 ref={heading} tabIndex={-1}>
          {refreshError ? "取引を取得できませんでした" : "未確認の取引はありません"}
        </h2>
      ) : (
        <>
          <div className="review-overview">
            <output>未確認 {pending.length}件</output>
            <ReviewBatch
              household={household}
              purchases={pending}
              disabled={Boolean(refreshError) || dirty || undoBusy || queueBusy || awaitingSave}
              onConflict={refresh}
              onApplied={(rows) => markHandled(rows, `${rows.length}件を確定しました`)}
            />
          </div>
          <article className="review-overview">
            <div>
              <h2 ref={heading} tabIndex={-1}>
                {active.merchant || "店名なし"}
              </h2>
              <p>{purchaseOccurredAtLabel(active.occurredAt, active.datePrecision)}</p>
            </div>
            <strong>{formatYen(active.totalYen)}</strong>
          </article>
          <PurchaseReviewCard
            key={active.id}
            household={household}
            purchase={active}
            readAttachments={readAttachments}
            renderEditor={renderEditor}
            review={review}
            dirty={dirty}
            reportDirty={(value) => {
              if (value) setReviewed(active);
              reportDirty(value);
            }}
            blocked={undoBusy || awaitingSave || (dirty && !selected)}
            reportBusy={setQueueBusy}
            onSaved={() => {
              setReviewed(active);
              setAwaitingRevision({ id: active.id, revision: active.revision });
              reportDirty(false);
              refresh();
            }}
            onConflict={refresh}
            onDecision={(decision) =>
              markHandled([active], decision === "CONFIRM" ? "確定しました" : "却下しました")
            }
          />
        </>
      )}
    </>
  );
}

function attachmentContentUrl(id: string) {
  return `/documents/${encodeURIComponent(id)}/content`;
}

function PurchaseReviewCard({
  household,
  purchase,
  readAttachments,
  renderEditor,
  review,
  dirty,
  reportDirty,
  blocked,
  reportBusy,
  onDecision,
  onSaved,
  onConflict,
}: {
  household: Household;
  purchase: Purchase;
  readAttachments: (purchaseId: string, signal?: AbortSignal) => Promise<readonly Attachment[]>;
  renderEditor: (props: EditorOptions) => ReactNode;
  review: Reviewer;
  dirty: boolean;
  reportDirty: (value: boolean) => void;
  blocked: boolean;
  reportBusy: (value: boolean) => void;
  onDecision: (decision: Decision) => void;
  onSaved: () => void;
  onConflict: () => void;
}) {
  const [dialog, setDialog] = useState<Decision | null>(null);
  const [editing, setEditing] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");
  const busy = useRef(false);
  const attempt = useRef<{ decision: Decision; revision: number; key: string }>(null);
  const [conflict, setConflict] = useState<number>();
  const attachments = useQuery({
    queryKey: ["review-attachments", household.id, purchase.id],
    queryFn: ({ signal }) => readAttachments(purchase.id, signal),
    enabled: purchase.hasEvidence,
  });
  const linkedItems = new Set(
    (attachments.data ?? []).flatMap(({ itemId }) => (itemId ? [itemId] : [])),
  );
  const documents = [
    ...new Map((attachments.data ?? []).map((entry) => [entry.documentId, entry])).values(),
  ];
  const stale = conflict === purchase.revision;
  const submit = async (decision: Decision) => {
    if (
      busy.current ||
      blocked ||
      stale ||
      dirty ||
      editing ||
      (decision === "CONFIRM" && !canConfirmPurchase(purchase))
    )
      return;
    if (attempt.current?.decision !== decision || attempt.current.revision !== purchase.revision) {
      attempt.current = { decision, revision: purchase.revision, key: makeIdempotencyKey() };
    }
    busy.current = true;
    setSubmitting(true);
    reportBusy(true);
    setError("");
    try {
      await review({
        purchaseId: purchase.id,
        expectedRevision: purchase.revision,
        idempotencyKey: attempt.current.key,
        decision,
      });
      onDecision(decision);
    } catch (reason) {
      if (reason instanceof MutationUserError && reason.code === "CONFLICT") {
        setConflict(purchase.revision);
        setError("取引が更新されました。最新の内容を確認してください。");
        onConflict();
      } else setError(errorMessage(reason));
    } finally {
      busy.current = false;
      setSubmitting(false);
      reportBusy(false);
    }
  };
  const payer = purchase.payer;
  const payerLabel =
    payer?.kind === "SHARED"
      ? "共用"
      : payer?.kind === "MEMBER"
        ? household.members.find(({ id }) => id === payer.memberId)?.displayName
        : purchase.paymentAllocations
            .map(({ account }) => account?.name)
            .filter(Boolean)
            .join("・");
  return (
    <>
      <div className="review-workbench">
        <section className="panel" aria-label="レシートと添付">
          <h3>レシート・添付</h3>
          {attachments.isError && <InlineError message="添付を取得できませんでした。" />}
          {attachments.isError && (
            <button
              className="button button-soft"
              type="button"
              onClick={() => void attachments.refetch()}
            >
              再試行
            </button>
          )}
          {purchase.hasEvidence && attachments.isPending && <output>読み込み中…</output>}
          {!purchase.hasEvidence && <p>添付なし</p>}
          {documents.map(({ documentId, mimeType }, index) => (
            <div key={documentId}>
              <a href={attachmentContentUrl(documentId)} target="_blank" rel="noreferrer">
                添付 {index + 1}を開く
              </a>
              {mimeType.startsWith("image/") && (
                <div className="review-attachment-preview">
                  <img alt={`添付 ${index + 1}`} src={attachmentContentUrl(documentId)} />
                </div>
              )}
            </div>
          ))}
        </section>
        <section className="panel" aria-label="取引の内容">
          <h3>支払元 {payerLabel || "未確認"}</h3>
          {editing ? (
            renderEditor({
              purchase,
              linkedItems,
              onDirty: () => reportDirty(true),
              onCancel: () => {
                reportDirty(false);
                setEditing(false);
              },
              onSaved: () => {
                onSaved();
                setEditing(false);
              },
            })
          ) : (
            <>
              <ul className="review-allocation">
                {purchase.items.map((item) => (
                  <li key={item.id}>
                    <strong>
                      {item.name} · {formatYen(item.amountYen)}
                    </strong>
                    <div className="review-allocation">
                      {(item.memberAllocations ?? []).map(({ memberId, amountYen }) => (
                        <span key={memberId}>
                          {household.members.find(({ id }) => id === memberId)?.displayName ??
                            "退会済み"}{" "}
                          {formatYen(amountYen)}
                        </span>
                      ))}
                    </div>
                  </li>
                ))}
              </ul>
              {payer && (
                <button
                  className="button button-soft"
                  type="button"
                  disabled={
                    submitting ||
                    stale ||
                    blocked ||
                    (purchase.hasEvidence && !attachments.isSuccess)
                  }
                  onClick={() => setEditing(true)}
                >
                  編集
                </button>
              )}
            </>
          )}
        </section>
      </div>
      {error && <InlineError message={error} />}
      <div className="review-actions">
        <button
          className="button button-soft"
          type="button"
          disabled={blocked || submitting || editing || stale}
          onClick={() => setDialog("REJECT")}
        >
          却下
        </button>
        <button
          className="button button-primary"
          type="button"
          disabled={blocked || submitting || editing || stale || !canConfirmPurchase(purchase)}
          onClick={() => void submit("CONFIRM")}
        >
          {submitting ? "保存中…" : "確定"}
        </button>
      </div>
      <ConfirmDialog
        open={dialog !== null}
        onOpenChange={(open) => {
          if (!open) setDialog(null);
        }}
        title="この取引を却下しますか？"
        description={purchase.status === "DRAFT" ? "" : "この画面から元に戻せません。"}
        cancelLabel="戻る"
        confirmLabel="却下する"
        tone="danger"
        confirmDisabled={blocked || submitting || editing || stale}
        onConfirm={() => {
          setDialog(null);
          void submit("REJECT");
        }}
      />
    </>
  );
}
