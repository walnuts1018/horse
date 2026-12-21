import { Menu } from "@base-ui/react/menu";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Ellipsis, Pencil, X } from "lucide-react";
import {
  startTransition,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { purchaseOccurredAtLabel, useHouseholdPurchases } from "../../../entities/purchase";
import {
  makeIdempotencyKey,
  MutationUserError,
  type Household,
  type Purchase,
  type PurchaseEvidence,
} from "../../../shared/api";
import { errorMessage, formatYen } from "../../../shared/lib";
import { ConfirmDialog, EditSurface, InlineError } from "../../../shared/ui";
import {
  canConfirmPurchase,
  isLocallyHandled,
  pendingPurchasesByAmount,
} from "../model/review-queue";
import { ReviewBatch } from "./review-batch";
import { ReviewEvidence } from "./review-evidence";
import { ReviewImpactDialog } from "./review-impact-dialog";

import "./purchase-review.css";

type Decision = "CONFIRM" | "REJECT" | "DELETE";
export type ReviewCommand = {
  purchaseId: string;
  expectedRevision: number;
  idempotencyKey: string;
  decision: Decision | "REOPEN";
};
type UndoReceipt = { purchase: Purchase; expectedRevision: number };
const noDeletedPurchases: readonly Purchase[] = [];
type Reviewer = (command: ReviewCommand) => Promise<void>;
type EditorOptions = {
  purchase: Purchase;
  onDirty: () => void;
  onCancel: () => void;
  onSaved: () => void;
  onPendingChange?: (pending: boolean) => void;
  linkedItems: Set<string>;
  payerFirst?: boolean;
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
  readAttachments: (
    purchaseId: string,
    signal?: AbortSignal,
  ) => Promise<readonly PurchaseEvidence[]>;
  renderEditor: (props: EditorOptions) => ReactNode;
  review: Reviewer;
}) {
  const data = useHouseholdPurchases(household.id, 25, {
    reviewStatus: "PENDING",
    highestAmountFirst: true,
  });
  const recovery = useHouseholdPurchases(household.id, 25, { reviewStatus: "DELETED" });
  const refresh = () => {
    data.refresh();
    recovery.refresh();
  };
  const reconnect = () => {
    if (data.subscriptionNeedsReconnect) data.retrySubscription();
    if (recovery.subscriptionNeedsReconnect) recovery.retrySubscription();
    startTransition(refresh);
  };
  const refreshAfterResume = useEffectEvent(reconnect);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const onResume = () => {
      if (document.visibilityState !== "visible" || !navigator.onLine) return;
      // 復帰時にfocusとvisibilitychangeが重なるため、同じ一覧を一度だけ取り直す。
      clearTimeout(timer);
      timer = setTimeout(() => refreshAfterResume(), 100);
    };
    window.addEventListener("focus", onResume);
    window.addEventListener("online", onResume);
    document.addEventListener("visibilitychange", onResume);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", onResume);
      window.removeEventListener("online", onResume);
      document.removeEventListener("visibilitychange", onResume);
    };
  }, []);
  return (
    <PurchaseReviewQueueView
      household={household}
      onUnsavedChanges={onUnsavedChanges}
      readAttachments={readAttachments}
      renderEditor={renderEditor}
      review={review}
      purchases={data.purchases}
      loading={data.loadingMore || data.refreshing}
      totalCount={data.totalCount}
      hasMore={data.hasNextPage}
      onLoadMore={data.hasNextPage && !data.refreshError ? data.loadMore : undefined}
      refresh={refresh}
      deleted={recovery.purchases}
      deletedHasNext={recovery.hasNextPage}
      deletedLoadingMore={recovery.loadingMore}
      deletedLoadMore={recovery.loadMore}
      deletedError={recovery.moreError}
      refreshError={data.moreError}
      subscriptionError={data.subscriptionError || recovery.subscriptionError}
      reconnect={reconnect}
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
  totalCount,
  hasMore = false,
  onLoadMore,
  refresh,
  refreshError,
  subscriptionError = "",
  reconnect,
  deleted = noDeletedPurchases,
  deletedHasNext = false,
  deletedLoadingMore = false,
  deletedLoadMore,
  deletedError,
}: {
  household: Household;
  onUnsavedChanges: (value: boolean) => void;
  readAttachments: (
    purchaseId: string,
    signal?: AbortSignal,
  ) => Promise<readonly PurchaseEvidence[]>;
  renderEditor: (props: EditorOptions) => ReactNode;
  review: Reviewer;
  purchases: readonly Purchase[];
  loading: boolean;
  totalCount?: number;
  hasMore?: boolean;
  onLoadMore?: () => void;
  refresh: () => void;
  refreshError: string;
  subscriptionError?: string;
  reconnect?: () => void;
  deleted?: readonly Purchase[];
  deletedHasNext?: boolean;
  deletedLoadingMore?: boolean;
  deletedLoadMore?: () => void;
  deletedError?: string;
}) {
  const transactionTitleId = useId();
  const [handled, setHandled] = useState<ReadonlyMap<string, number>>(() => new Map());
  const [notice, setNotice] = useState("");
  const [undo, setUndo] = useState<UndoReceipt[]>([]);
  const [lastUndo, setLastUndo] = useState<string>();
  const [restored, setRestored] = useState<ReadonlySet<string>>(new Set());
  const restorationKeys = useRef(new Map<string, string>());
  const [undoBusy, setUndoBusy] = useState(false);
  const [queueBusy, setQueueBusy] = useState(false);
  const [awaitingRevision, setAwaitingRevision] = useState<{ id: string; revision: number }>();
  const undoInFlight = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const [focusRequest, setFocusRequest] = useState(0);
  const pending = pendingPurchasesByAmount(purchases, handled);
  const locallyHandled = purchases.filter(
    (purchase) => purchase.reviewStatus === "PENDING" && isLocallyHandled(purchase, handled),
  ).length;
  const remaining = Math.max(
    pending.length,
    (totalCount ?? pending.length + locallyHandled) - locallyHandled,
  );
  useEffect(() => {
    if (pending.length <= 5 && hasMore && !loading && !refreshError && onLoadMore) {
      queueMicrotask(onLoadMore);
    }
  }, [hasMore, loading, onLoadMore, pending.length, refreshError]);
  const pendingRevisions = new Map(pending.map(({ id, revision }) => [id, revision]));
  const visibleUndo = undo.filter(({ purchase, expectedRevision }) => {
    const pendingRevision = pendingRevisions.get(purchase.id);
    return pendingRevision === undefined || pendingRevision < expectedRevision;
  });
  if (visibleUndo.length !== undo.length) setUndo(visibleUndo);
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

  const markHandled = (rows: Purchase[], message: string, decision: Decision = "CONFIRM") => {
    setNotice(message);
    setHandled((current) => {
      const revisions = new Map(current);
      for (const { id, revision } of rows) {
        revisions.set(id, Math.max(revisions.get(id) ?? revision, revision));
      }
      return revisions;
    });
    const ids = new Set(rows.map(({ id }) => id));
    setLastUndo(
      decision !== "DELETE" && rows.length === 1 && rows[0]?.status === "DRAFT"
        ? rows[0].id
        : undefined,
    );
    setUndo((current) => [
      ...(decision === "DELETE"
        ? []
        : rows
            .filter(({ status }) => status === "DRAFT")
            .map((purchase) => ({ purchase, expectedRevision: purchase.revision + 1 }))),
      ...current.filter(({ purchase }) => !ids.has(purchase.id)),
    ]);
    setReviewed(undefined);
    reportDirty(false);
    setFocusRequest((current) => current + 1);
    refresh();
  };

  async function reopen(receipt: UndoReceipt) {
    if (undoInFlight.current || queueBusy || dirty) return;
    const key = recoveryKey(receipt);
    const idempotencyKey = restorationKeys.current.get(key) ?? makeIdempotencyKey();
    restorationKeys.current.set(key, idempotencyKey);
    undoInFlight.current = true;
    setUndoBusy(true);
    try {
      await review({
        purchaseId: receipt.purchase.id,
        expectedRevision: receipt.expectedRevision,
        decision: "REOPEN",
        idempotencyKey,
      });
      setUndo((current) => current.filter((entry) => entry !== receipt));
      setRestored((current) => new Set([...current, key]));
      restorationKeys.current.delete(key);
      setNotice("未確認に戻しました");
      setLastUndo(undefined);
      setFocusRequest((current) => current + 1);
      refresh();
    } catch (error) {
      if (error instanceof MutationUserError && error.code === "CONFLICT") {
        setUndo((current) => current.filter((entry) => entry !== receipt));
        restorationKeys.current.delete(key);
        setNotice("取引が更新されました。");
        refresh();
      } else {
        setNotice(errorMessage(error));
      }
    } finally {
      undoInFlight.current = false;
      setUndoBusy(false);
    }
  }

  return (
    <>
      {refreshError && <InlineError message={refreshError} />}
      {refreshError && (
        <button className="button button-soft" type="button" onClick={onLoadMore ?? refresh}>
          再読み込み
        </button>
      )}
      {!refreshError && subscriptionError && reconnect && (
        <div className="review-overview">
          <InlineError message="取引の自動更新が止まっています" />
          <button className="button button-soft" type="button" onClick={reconnect}>
            再接続
          </button>
        </div>
      )}
      {notice && (
        <div className="review-feedback">
          <output aria-live="polite">{notice}</output>
          {visibleUndo
            .filter(({ purchase }) => purchase.id === lastUndo)
            .map((receipt) => (
              <button
                className="text-button"
                key={recoveryKey(receipt)}
                type="button"
                aria-label={`${receipt.purchase.merchant || "店名なし"}の取引を未確認に戻す`}
                disabled={undoBusy || queueBusy || dirty}
                onClick={() => void reopen(receipt)}
              >
                元に戻す
              </button>
            ))}
        </div>
      )}
      {active && <output className="review-queue-state">未確認 {remaining}件</output>}
      {!active ? (
        <h2 ref={heading} tabIndex={-1}>
          {refreshError
            ? "取引を取得できませんでした"
            : hasMore || loading
              ? "次の取引を読み込んでいます…"
              : "未確認の取引はありません"}
        </h2>
      ) : (
        <article className="review-card panel" aria-labelledby={transactionTitleId}>
          <header className="review-card-heading">
            <div>
              <h2 id={transactionTitleId} ref={heading} tabIndex={-1}>
                {active.merchant || "店名なし"}
              </h2>
              <p>{purchaseOccurredAtLabel(active.occurredAt, active.datePrecision)}</p>
            </div>
            <strong className="review-card-amount">{formatYen(active.totalYen)}</strong>
          </header>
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
              markHandled(
                [active],
                {
                  CONFIRM: "確定しました",
                  REJECT: "却下しました",
                  DELETE: "削除しました",
                }[decision],
                decision,
              )
            }
          />
        </article>
      )}
      {active && (
        <div className="review-queue-tools">
          <ReviewBatch
            household={household}
            purchases={pending}
            disabled={Boolean(refreshError) || dirty || undoBusy || queueBusy || awaitingSave}
            onConflict={refresh}
            onApplied={(rows) => markHandled(rows, `${rows.length}件を確定しました`)}
          />
          <ReviewImpactDialog householdId={household.id} />
        </div>
      )}
      <ReviewRecovery
        title="確認の取り消し"
        entries={visibleUndo.filter(({ purchase }) => purchase.id !== lastUndo)}
        disabled={undoBusy || queueBusy || dirty}
        onRestore={reopen}
      />
      <ReviewRecovery
        title="削除済み"
        entries={deleted
          .filter(
            (purchase) =>
              purchase.status === "DRAFT" &&
              purchase.reviewStatus === "DELETED" &&
              !restored.has(recoveryKey({ purchase, expectedRevision: purchase.revision })),
          )
          .map((purchase) => ({ purchase, expectedRevision: purchase.revision }))}
        disabled={undoBusy || queueBusy || dirty}
        onRestore={reopen}
        error={deletedError}
        onRetry={refresh}
        onMore={deletedHasNext ? deletedLoadMore : undefined}
        loadingMore={deletedLoadingMore}
      />
    </>
  );
}

function recoveryKey({ purchase, expectedRevision }: UndoReceipt) {
  return `${purchase.id}:${expectedRevision}`;
}

function ReviewRecovery({
  title,
  entries,
  disabled,
  onRestore,
  error,
  onRetry,
  onMore,
  loadingMore,
}: {
  title: string;
  entries: UndoReceipt[];
  disabled: boolean;
  onRestore: (entry: UndoReceipt) => Promise<void>;
  error?: string;
  onRetry?: () => void;
  onMore?: () => void;
  loadingMore?: boolean;
}) {
  const rowId = useId();
  if (entries.length === 0 && !error && !onMore) return null;
  return (
    <details className="review-recovery">
      <summary>{onMore ? title : `${title} (${entries.length}件)`}</summary>
      {entries.map((entry) => (
        <div key={recoveryKey(entry)} className="review-overview">
          <span id={`${rowId}-${entry.purchase.id}`}>
            {entry.purchase.merchant || "店名なし"} · {formatYen(entry.purchase.totalYen)}
            <small>
              {purchaseOccurredAtLabel(entry.purchase.occurredAt, entry.purchase.datePrecision)}
            </small>
          </span>
          <button
            className="button button-soft"
            type="button"
            aria-describedby={`${rowId}-${entry.purchase.id}`}
            disabled={disabled}
            onClick={() => void onRestore(entry)}
          >
            未確認に戻す
          </button>
        </div>
      ))}
      {error && <InlineError message={error} />}
      {error && onRetry && (
        <button type="button" className="button button-soft" onClick={onRetry}>
          再読み込み
        </button>
      )}
      {onMore && (
        <button
          type="button"
          className="button button-soft"
          disabled={loadingMore}
          onClick={onMore}
        >
          さらに表示
        </button>
      )}
    </details>
  );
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
  readAttachments: (
    purchaseId: string,
    signal?: AbortSignal,
  ) => Promise<readonly PurchaseEvidence[]>;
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
  const [editSaving, setEditSaving] = useState(false);
  const [discardEdit, setDiscardEdit] = useState(false);
  const [editPayerFirst, setEditPayerFirst] = useState(false);
  const editTrigger = useRef<HTMLButtonElement>(null);
  const decisionTrigger = useRef<HTMLButtonElement>(null);
  const openEditors = useRef<HTMLDivElement>(null);
  const editorTitle = useRef<HTMLHeadingElement>(null);
  const [memoEditor, setMemoEditor] = useState<{
    id: string;
    index: number;
    entries: readonly PurchaseEvidence[];
  } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");
  const busy = useRef(false);
  const attempt = useRef<{ decision: Decision; revision: number; key: string }>(null);
  const [conflict, setConflict] = useState<number>();
  const queryClient = useQueryClient();
  const evidenceKey = ["review-attachments", household.id, purchase.id, purchase.revision];
  const attachments = useQuery({
    queryKey: evidenceKey,
    queryFn: ({ signal }) => readAttachments(purchase.id, signal),
    enabled: purchase.hasEvidence,
    gcTime: 0,
    retry: false,
  });
  const evidence = purchase.hasEvidence && attachments.isSuccess ? attachments.data : [];
  const linkedItems = new Set(evidence.flatMap(({ itemId }) => (itemId ? [itemId] : [])));
  const displayedEvidence = evidence.filter(({ documentId }) => documentId !== memoEditor?.id);
  if (memoEditor) {
    // 更新された添付一覧にメモがない場合も、編集中の文章は閉じるまで残す。
    displayedEvidence.splice(memoEditor.index, 0, ...memoEditor.entries);
  }
  const showEvidence =
    displayedEvidence.length > 0 || (purchase.hasEvidence && !attachments.isSuccess);
  const stale = conflict === purchase.revision;
  const missingPayer = !canConfirmPurchase(purchase);
  const editAvailable = Boolean(purchase.payer) || (purchase.status === "DRAFT" && missingPayer);
  const attachmentsPending = purchase.hasEvidence && !attachments.isSuccess;
  const editDisabled = submitting || memoEditor !== null || stale || blocked || attachmentsPending;
  const decisionDisabled = blocked || submitting || stale;
  const startEditing = (payerFirst: boolean) => {
    setEditPayerFirst(payerFirst);
    setEditing(true);
  };
  const closeEditor = () => {
    setDiscardEdit(false);
    reportDirty(false);
    setEditing(false);
  };
  const requestEditorClose = () => {
    if (editSaving) return;
    if (dirty) setDiscardEdit(true);
    else closeEditor();
  };
  const submit = async (decision: Decision) => {
    if (
      busy.current ||
      blocked ||
      stale ||
      dirty ||
      editing ||
      (decision === "CONFIRM" && !canConfirmPurchase(purchase)) ||
      (decision === "DELETE" && purchase.status !== "DRAFT")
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
        {showEvidence && (
          <section className="review-section" aria-label="レシート・添付">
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
            <ReviewEvidence
              entries={displayedEvidence}
              items={purchase.items}
              memoActions={{
                editingId: memoEditor?.id ?? null,
                disabled: blocked || editing || submitting || stale,
                onEditingChange: (id) => {
                  setMemoEditor(
                    id === null
                      ? null
                      : {
                          id,
                          index: evidence.findIndex(({ documentId }) => documentId === id),
                          entries: evidence.filter(({ documentId }) => documentId === id),
                        },
                  );
                  reportDirty(id !== null);
                },
                onSaved: async (id, memo) => {
                  await queryClient.cancelQueries({ queryKey: evidenceKey, exact: true });
                  queryClient.setQueryData<readonly PurchaseEvidence[]>(evidenceKey, (current) =>
                    current?.map((entry) => (entry.documentId === id ? { ...entry, memo } : entry)),
                  );
                },
                readLatest: async (id) => {
                  const result = await attachments.refetch({ throwOnError: true });
                  return result.data?.find(({ documentId }) => documentId === id)?.memo ?? null;
                },
              }}
            />
          </section>
        )}
        <section className="review-section" aria-label="取引の内容">
          <div className="review-section-heading">
            <h3>
              <span>支払い元</span> {payerLabel || "未確認"}
            </h3>
            {editAvailable && !missingPayer && (
              <button
                ref={editTrigger}
                className="button icon-button review-edit-trigger"
                type="button"
                aria-label="会計を編集"
                title="会計を編集"
                disabled={editDisabled}
                onClick={() => startEditing(false)}
              >
                <Pencil size={17} aria-hidden />
              </button>
            )}
          </div>
          <ul className="review-allocation">
            {purchase.items.map((item) => (
              <li key={item.id}>
                <div className="review-item-line">
                  <strong>{item.name}</strong>
                  <span>{formatYen(item.amountYen)}</span>
                </div>
                <div className="review-item-members">
                  {item.amountYen !== 0 && !item.memberAllocations?.length && (
                    <span className="review-missing">負担未設定</span>
                  )}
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
        </section>
      </div>
      {memoEditor === null && (
        <footer className="review-decision">
          {error && <InlineError message={error} />}
          {blocked && !error && <output>取引を更新中…</output>}
          {missingPayer && !editAvailable && !blocked && (
            <p className="review-missing">支払い元が未確認です</p>
          )}
          <div className="review-actions">
            <Menu.Root>
              <Menu.Trigger
                ref={decisionTrigger}
                className="button icon-button"
                type="button"
                aria-label="確認のその他の操作"
                title="確認のその他の操作"
                disabled={decisionDisabled || dirty}
              >
                <Ellipsis size={20} aria-hidden />
              </Menu.Trigger>
              <Menu.Portal>
                <Menu.Positioner className="floating-positioner" align="start" sideOffset={6}>
                  <Menu.Popup className="household-menu review-decision-menu">
                    <Menu.Item onClick={() => setDialog("REJECT")}>却下</Menu.Item>
                    {purchase.status === "DRAFT" && (
                      <Menu.Item onClick={() => setDialog("DELETE")}>削除</Menu.Item>
                    )}
                  </Menu.Popup>
                </Menu.Positioner>
              </Menu.Portal>
            </Menu.Root>
            {missingPayer && editAvailable ? (
              <button
                ref={editTrigger}
                className="button button-primary"
                type="button"
                disabled={editDisabled}
                onClick={() => startEditing(true)}
              >
                {attachmentsPending ? "添付を取得中…" : "支払い元を選ぶ"}
              </button>
            ) : (
              <button
                className="button button-primary"
                type="button"
                disabled={decisionDisabled || dirty || missingPayer}
                onClick={() => void submit("CONFIRM")}
              >
                {submitting ? "保存中…" : "確定"}
              </button>
            )}
          </div>
        </footer>
      )}
      <EditSurface.Root
        open={editing}
        disablePointerDismissal={editSaving || dirty}
        onOpenChange={(open, event) => {
          if (open) return;
          if (editSaving || dirty) event.cancel();
          requestEditorClose();
        }}
      >
        <EditSurface.Portal>
          <EditSurface.Backdrop className="dialog-backdrop" />
          <EditSurface.Popup
            className="review-edit-popup"
            initialFocus={(method) =>
              editPayerFirst && method === "keyboard"
                ? (openEditors.current?.querySelector<HTMLSelectElement>('select[name="payer"]') ??
                  editorTitle.current)
                : editorTitle.current
            }
            finalFocus={() => editTrigger.current}
          >
            <header className="dialog-header">
              <EditSurface.Title ref={editorTitle} tabIndex={-1}>
                {editPayerFirst ? "支払い元を選ぶ" : "会計を編集"}
              </EditSurface.Title>
              <EditSurface.Close
                className="button icon-button"
                aria-label="閉じる"
                disabled={editSaving}
              >
                <X size={18} aria-hidden />
              </EditSurface.Close>
            </header>
            <div ref={openEditors} className="review-edit-form">
              {renderEditor({
                purchase,
                linkedItems,
                payerFirst: editPayerFirst,
                onDirty: () => reportDirty(true),
                onCancel: requestEditorClose,
                onPendingChange: setEditSaving,
                onSaved: () => {
                  onSaved();
                  closeEditor();
                },
              })}
            </div>
            <ConfirmDialog
              open={discardEdit}
              onOpenChange={(open) => {
                if (!open) setDiscardEdit(false);
              }}
              title="編集内容を破棄しますか？"
              description=""
              cancelLabel="編集を続ける"
              confirmLabel="破棄する"
              tone="danger"
              onConfirm={closeEditor}
            />
          </EditSurface.Popup>
        </EditSurface.Portal>
      </EditSurface.Root>
      <ConfirmDialog
        open={dialog !== null}
        onOpenChange={(open) => {
          if (!open) setDialog(null);
        }}
        title={dialog === "DELETE" ? "この取引を削除しますか？" : "この取引を却下しますか？"}
        description={purchase.status === "DRAFT" ? "" : "この画面から元に戻せません。"}
        cancelLabel="キャンセル"
        finalFocus={() => decisionTrigger.current}
        confirmLabel={dialog === "DELETE" ? "削除する" : "却下する"}
        tone="danger"
        confirmDisabled={blocked || submitting || editing || dirty || stale}
        onConfirm={() => {
          setDialog(null);
          if (dialog) void submit(dialog);
        }}
      />
    </>
  );
}
