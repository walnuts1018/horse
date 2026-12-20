import { useEffect, useRef, useState } from "react";

import type { LedgerSearch } from "../model/ledger-search";

import { categoryOptions } from "../../../entities/household";
import { useHouseholdPurchases, usePurchaseById } from "../../../entities/purchase";
import { makeIdempotencyKey, type Household, type Purchase } from "../../../shared/api";
import { errorMessage, formatTokyoDateTimeLocal, formatYen } from "../../../shared/lib";
import { InlineError, useConfirm } from "../../../shared/ui";
import { reviewPurchase } from "../api/review-purchase";
import { useLedgerItemBulkEdit } from "../model/ledger-item-bulk-edit";
import { canSelectLedgerItems } from "../model/ledger-item-selection";
import { purchaseSelectionAction, type LedgerSelectionProps } from "../model/ledger-selection-mode";
import { usePurchaseBulkEdit } from "../model/purchase-bulk-edit";
import { getRemainingRefundAmount } from "../model/purchase-correction";
import { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";
import { usePurchaseEvidence } from "../model/use-purchase-evidence";
import { CorrectRecordedPurchaseForm } from "./correct-recorded-purchase-form";
import { EditPendingPurchaseForm } from "./edit-pending-purchase-form";
import { LedgerSelectionControls } from "./ledger-range-toggle";
import { PurchaseCorrection } from "./purchase-correction";
import { PurchaseEditForm } from "./purchase-edit-form";
import { PurchaseEvidence } from "./purchase-evidence";
import { PurchaseItemEditor } from "./purchase-item-editor";
import { PurchaseOriginalAllocation, PurchaseOverview } from "./purchase-overview";
import { PurchaseRemovalAction } from "./purchase-removal-action";
import { PurchaseReviewActions } from "./purchase-review-actions";

import styles from "./ledger-search.module.css";

type PurchaseQueryState = ReturnType<typeof useHouseholdPurchases>;

export function LedgerPurchasesList({
  household,
  purchases,
  filters,
  onFiltersChange,
  onClearFilters,
  purchaseBulkEdit,
  ledgerItemBulkEdit,
  selectionMode,
  onSelectionModeChange,
  onSelectionRangeChange,
  purchaseEditor,
  linkedPurchase,
  correctionPages,
  loadCorrections,
  refresh,
  refreshError,
  refreshing,
  subscriptionError,
  retrySubscription,
  highlightedEvidenceItem,
  setHighlightedEvidenceItem,
  filtersActive,
  loadingMore,
  moreError,
  hasNextPage,
  onAdd,
  onUnsavedChanges,
}: {
  household: Household;
  purchases: Purchase[];
  filters: LedgerSearch;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onClearFilters: () => void;
  purchaseBulkEdit: ReturnType<typeof usePurchaseBulkEdit>;
  ledgerItemBulkEdit: ReturnType<typeof useLedgerItemBulkEdit>;
  purchaseEditor: ReturnType<typeof useLedgerPurchaseEditor>;
  linkedPurchase: ReturnType<typeof usePurchaseById>;
  correctionPages: PurchaseQueryState["correctionPages"];
  loadCorrections: PurchaseQueryState["loadCorrections"];
  refresh: () => void | Promise<void>;
  refreshError: string;
  refreshing: boolean;
  subscriptionError: string;
  retrySubscription: () => void;
  highlightedEvidenceItem: string | null;
  setHighlightedEvidenceItem: (itemId: string | null) => void;
  filtersActive: boolean;
  loadingMore: boolean;
  moreError: string;
  hasNextPage: boolean;
  onAdd?: () => void;
  onUnsavedChanges?: (dirty: boolean) => void;
} & LedgerSelectionProps) {
  const categories = categoryOptions(household.categories);
  const loadingFirstPage = !moreError && (loadingMore || hasNextPage);
  const expandedToggle = useRef<HTMLButtonElement>(null);
  const listRegion = useRef<HTMLElement>(null);
  const restoreListFocus = useRef(false);
  const [editingPending, setEditingPending] = useState<string | null>(null);
  const [adjusting, setAdjusting] = useState<string | null>(null);
  const [editingRecordedDirty, setEditingRecordedDirty] = useState(false);
  const [memoEditingId, setMemoEditingId] = useState<string | null>(null);
  const confirm = useConfirm();
  useEffect(() => {
    onUnsavedChanges?.(editingRecordedDirty || memoEditingId !== null);
    return () => onUnsavedChanges?.(false);
  }, [editingRecordedDirty, memoEditingId, onUnsavedChanges]);
  const discardRecordedEdit = async () => {
    if (
      editingRecordedDirty &&
      !(await confirm({
        title: "未保存の変更を破棄しますか？",
        confirmLabel: "破棄する",
        tone: "danger",
      }))
    )
      return false;
    setEditingRecordedDirty(false);
    setEditingPending(null);
    setAdjusting(null);
    return true;
  };
  const expanded = filters.purchaseId || null;
  const [removal, setRemoval] = useState<{
    purchaseId: string;
    householdId: string;
    restoreRevision?: number;
    restoreKey: string;
  } | null>(null);
  const [restorePending, setRestorePending] = useState(false);
  const [removalError, setRemovalError] = useState("");
  const removalBusy = useRef(false);
  const currentRemoval = removal?.householdId === household.id ? removal : null;
  const refreshAfterRemoval = async () => {
    try {
      await refresh();
    } catch (cause) {
      setRemovalError(errorMessage(cause));
    }
  };
  const restoreRemoval = async () => {
    if (removalBusy.current || !currentRemoval?.restoreRevision) return;
    removalBusy.current = true;
    setRestorePending(true);
    setRemovalError("");
    try {
      await reviewPurchase({
        purchaseId: currentRemoval.purchaseId,
        expectedRevision: currentRemoval.restoreRevision,
        decision: "REOPEN",
        idempotencyKey: currentRemoval.restoreKey,
      });
      setRemoval(null);
      await refreshAfterRemoval();
    } catch (cause) {
      setRemovalError(errorMessage(cause));
    } finally {
      removalBusy.current = false;
      setRestorePending(false);
    }
  };
  const visibleExpanded = purchases.some(({ id }) => id === expanded) ? expanded : null;
  const [lastReview, setLastReview] = useState<{
    purchaseId: string;
    nextId: string | undefined;
    decision: "CONFIRM" | "REJECT";
  } | null>(null);
  const nextReview = useRef<HTMLButtonElement>(null);
  const reviewResult = useRef<HTMLElement>(null);
  const focusOpenedReview = useRef<string | null>(null);
  const inReviewQueue = filters.reviewStatusFilter === "PENDING";
  const reviewComplete = inReviewQueue && lastReview?.purchaseId === expanded && !visibleExpanded;
  const detachedPurchase = reviewComplete ? null : linkedPurchase.purchase;
  const displayedPurchases = detachedPurchase ? [detachedPurchase, ...purchases] : purchases;
  const openedPurchase = purchases.find(({ id }) => id === expanded) ?? detachedPurchase;
  const openedId = openedPurchase?.id;
  const detachedId = detachedPurchase?.id;
  const {
    evidence: purchaseEvidence,
    error: evidenceError,
    updateMemo,
    updateRationale,
  } = usePurchaseEvidence(
    openedPurchase?.id ?? null,
    refreshing || memoEditingId !== null,
    openedPurchase?.hasEvidence,
  );
  useEffect(() => {
    if (openedId && !Object.hasOwn(correctionPages, openedId)) void loadCorrections(openedId);
  }, [correctionPages, loadCorrections, openedId]);
  const pendingPurchases = inReviewQueue
    ? purchases.filter(
        ({ reviewStatus, status }) => reviewStatus === "PENDING" && status !== "CLOSED",
      )
    : [];
  const nextPending =
    pendingPurchases.find(({ id }) => id === lastReview?.nextId) ?? pendingPurchases.at(0);

  useEffect(() => {
    if (!expanded && restoreListFocus.current) {
      restoreListFocus.current = false;
      listRegion.current?.focus();
    }
    if (!openedId) return;
    const toggle = expandedToggle.current;
    if (
      focusOpenedReview.current === openedId ||
      (detachedId && document.activeElement === document.body)
    ) {
      focusOpenedReview.current = null;
      toggle?.focus({ preventScroll: true });
    }
    const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    toggle?.scrollIntoView({
      behavior: reduceMotion ? "instant" : "smooth",
      block: "nearest",
    });
  }, [detachedId, expanded, openedId]);

  useEffect(() => {
    if (reviewComplete) (nextReview.current ?? reviewResult.current)?.focus();
  }, [reviewComplete]);

  const {
    catalog,
    correctionTarget,
    editing,
    itemDrafts,
    postDraftPurchase,
    postingPurchase,
    purchaseDraft,
    purchaseSaveState,
    savePurchase,
    setCorrectionTarget,
    startCorrection,
    startEditing,
    updateItemDraft,
    updatePurchaseDraft,
    cancelEditing,
  } = purchaseEditor;
  const openPurchase = async (purchaseId: string) => {
    if ((editingPending || adjusting) && !(await discardRecordedEdit())) return;
    if (
      memoEditingId &&
      !(await confirm({
        title: "未保存の変更を破棄しますか？",
        confirmLabel: "破棄する",
        tone: "danger",
      }))
    )
      return;
    setMemoEditingId(null);
    if (editing !== null && editing !== purchaseId && !(await cancelEditing())) return;
    setHighlightedEvidenceItem(null);
    if (selectionMode?.kind === "items" && purchaseId !== selectionMode.purchaseId) {
      onSelectionModeChange(null);
    }
    restoreListFocus.current =
      !purchaseId && Boolean(detachedPurchase || linkedPurchase.unavailable);
    onFiltersChange({ purchaseId });
    if (
      purchaseId &&
      (!Object.hasOwn(correctionPages, purchaseId) || correctionPages[purchaseId]?.error)
    ) {
      void loadCorrections(purchaseId);
    }
  };

  const { pending: bulkPending, selectedItems, toggleSelection } = ledgerItemBulkEdit;
  const selectingPurchases = selectionMode?.kind === "purchases";
  const selectedPurchaseAction = purchases.find(({ id }) =>
    purchaseBulkEdit.selectedPurchases.has(id),
  );
  const selectedAction = selectedPurchaseAction
    ? purchaseSelectionAction(selectedPurchaseAction)
    : null;
  const visibleSelectablePurchaseIds = purchases.flatMap((purchase) => {
    const action = purchaseSelectionAction(purchase);
    return action && (!selectedAction || action === selectedAction) ? [purchase.id] : [];
  });
  const selectablePurchaseIds = new Set(visibleSelectablePurchaseIds);
  const selectingItems = selectionMode?.kind === "items";
  return (
    <>
      {currentRemoval && (
        <section className="ledger-review-result" aria-label="会計の操作結果">
          <output>
            {currentRemoval.restoreRevision ? "会計を削除しました。" : "会計を取り消しました。"}
          </output>
          {currentRemoval.restoreRevision && (
            <button
              className="text-button"
              type="button"
              disabled={restorePending}
              onClick={() => void restoreRemoval()}
            >
              元に戻す
            </button>
          )}
          {removalError && <InlineError message={removalError} />}
        </section>
      )}
      {reviewComplete && (
        <section
          ref={reviewResult}
          tabIndex={-1}
          className="ledger-review-result"
          aria-label="確認結果"
        >
          <output>
            {lastReview.decision === "CONFIRM" ? "確認済みにしました" : "却下しました"}
          </output>
          {nextPending && (
            <button
              ref={nextReview}
              className="button button-primary"
              type="button"
              onClick={() => {
                focusOpenedReview.current = nextPending.id;
                void openPurchase(nextPending.id);
              }}
            >
              次の買い物を確認
            </button>
          )}
        </section>
      )}
      {!selectingItems && (selectingPurchases || visibleSelectablePurchaseIds.length > 0) && (
        <LedgerSelectionControls
          active={selectingPurchases}
          count={purchaseBulkEdit.selectedCount}
          unit="件"
          range={selectionMode?.range ?? false}
          rangeAvailable={visibleSelectablePurchaseIds.length > 1}
          busy={purchaseBulkEdit.pending || bulkPending}
          onToggle={() => onSelectionModeChange(selectingPurchases ? null : { kind: "purchases" })}
          onToggleRange={onSelectionRangeChange}
          onClear={purchaseBulkEdit.clearSelection}
        />
      )}
      {!reviewComplete && linkedPurchase.loading && <output>会計を読み込んでいます</output>}
      {!reviewComplete && linkedPurchase.unavailable && (
        <div className="panel empty-state">
          <output>会計を表示できません</output>
          <button className="button button-soft" type="button" onClick={linkedPurchase.retry}>
            再試行
          </button>
          <button className="text-button" type="button" onClick={() => void openPurchase("")}>
            帳簿一覧に戻る
          </button>
        </div>
      )}
      <section
        ref={listRegion}
        aria-label="帳簿一覧"
        tabIndex={-1}
        className={
          displayedPurchases.length === 0 && !loadingFirstPage ? "ledger-list" : "panel ledger-list"
        }
      >
        {displayedPurchases.length === 0 && loadingFirstPage ? (
          <div className="skeleton-list">
            <i />
            <i />
            <i />
          </div>
        ) : displayedPurchases.length === 0 ? (
          <div className="panel empty-state">
            <p style={{ margin: 0 }}>
              {inReviewQueue && !refreshError && !hasNextPage
                ? "条件に一致する未確認の買い物はありません"
                : filtersActive
                  ? "条件に一致する買い物がありません"
                  : "まだ買い物が記録されていません"}
            </p>
            {filtersActive ? (
              <button className="button button-soft" type="button" onClick={onClearFilters}>
                絞り込みを解除
              </button>
            ) : onAdd && !inReviewQueue ? (
              <button className="button button-primary" type="button" onClick={onAdd}>
                買い物を追加
              </button>
            ) : null}
          </div>
        ) : (
          displayedPurchases.map((purchase) => (
            <div
              key={purchase.id}
              className={`ledger-entry ${expanded === purchase.id ? "ledger-expanded" : ""}`}
            >
              <PurchaseOverview
                purchase={purchase}
                members={household.members}
                expanded={expanded === purchase.id}
                toggleRef={expanded === purchase.id ? expandedToggle : undefined}
                detailsId={`ledger-purchase-detail-${purchase.id}`}
                selecting={selectingPurchases}
                selection={
                  selectingPurchases && selectablePurchaseIds.has(purchase.id)
                    ? {
                        checked: purchaseBulkEdit.selectedPurchases.has(purchase.id),
                        disabled: purchaseBulkEdit.pending,
                        onChange: (withRange) =>
                          purchaseBulkEdit.selectPurchase(
                            visibleSelectablePurchaseIds,
                            purchase.id,
                            withRange || selectionMode.range,
                          ),
                      }
                    : undefined
                }
                onToggle={() => void openPurchase(expanded === purchase.id ? "" : purchase.id)}
              />
              {expanded === purchase.id && (
                <div className="expanded-items" id={`ledger-purchase-detail-${purchase.id}`}>
                  {detachedId === purchase.id && (
                    <button
                      className="text-button"
                      type="button"
                      onClick={() => void openPurchase("")}
                    >
                      帳簿一覧に戻る
                    </button>
                  )}
                  <div className="ledger-purchase-columns">
                    <div className="ledger-purchase-items">
                      <div className="ledger-purchase-detail-heading">
                        <h3>{purchase.effectiveSettlement ? "登録時の品目" : "品目"}</h3>
                        {purchase.origin === "AI" && <small>AI入力</small>}
                      </div>
                      <PurchaseOriginalAllocation purchase={purchase} members={household.members} />
                      {purchase.payer &&
                        purchase.status === "DRAFT" &&
                        purchase.reviewStatus === "PENDING" &&
                        (editingPending === purchase.id ? (
                          <EditPendingPurchaseForm
                            key={purchase.id}
                            household={household}
                            purchase={purchase}
                            linkedItems={
                              new Set(
                                purchaseEvidence.flatMap(({ itemId }) => (itemId ? [itemId] : [])),
                              )
                            }
                            onDirty={() => setEditingRecordedDirty(true)}
                            onCancel={() => void discardRecordedEdit()}
                            onSaved={async () => {
                              setEditingRecordedDirty(false);
                              setEditingPending(null);
                              await refresh();
                            }}
                          />
                        ) : (
                          <button
                            className="text-button"
                            type="button"
                            disabled={memoEditingId !== null}
                            onClick={() => setEditingPending(purchase.id)}
                          >
                            買い物を編集
                          </button>
                        ))}
                      {editing === purchase.id && purchaseDraft ? (
                        <PurchaseEditForm
                          purchase={purchase}
                          draft={purchaseDraft}
                          itemDrafts={itemDrafts}
                          accounts={household.accounts}
                          saveState={purchaseSaveState}
                          onChange={updatePurchaseDraft}
                          onCancel={cancelEditing}
                          onSave={savePurchase}
                        >
                          <div className="purchase-edit-items">
                            {purchase.items.map((item, index) => (
                              <fieldset className="expanded-item-editor" key={item.id}>
                                <legend>{`品目 ${index + 1}`}</legend>
                                <PurchaseItemEditor
                                  item={item}
                                  draft={itemDrafts[item.id]}
                                  household={household}
                                  merchant={purchaseDraft.merchant}
                                  catalog={catalog}
                                  onChange={(updates) => updateItemDraft(item.id, updates)}
                                />
                              </fieldset>
                            ))}
                          </div>
                        </PurchaseEditForm>
                      ) : !purchase.payer && purchase.reviewStatus !== "REJECTED" ? (
                        <button
                          className="text-button"
                          type="button"
                          disabled={memoEditingId !== null}
                          onClick={() => startEditing(purchase)}
                        >
                          買い物を編集
                        </button>
                      ) : null}
                      {purchase.payer && purchase.reviewStatus === "CONFIRMED" && (
                        <CorrectRecordedPurchaseForm
                          key={purchase.id}
                          household={household}
                          purchase={purchase}
                          open={adjusting === purchase.id}
                          disabled={memoEditingId !== null}
                          onOpen={() => setAdjusting(purchase.id)}
                          onDirty={() => setEditingRecordedDirty(true)}
                          onCancel={() => {
                            setEditingRecordedDirty(false);
                            setAdjusting(null);
                          }}
                          onSaved={async () => {
                            setEditingRecordedDirty(false);
                            setAdjusting(null);
                            await refresh();
                          }}
                        />
                      )}
                      {!selectionMode && (
                        <PurchaseRemovalAction
                          householdId={household.id}
                          purchase={purchase}
                          disabled={
                            memoEditingId !== null ||
                            adjusting !== null ||
                            editingPending !== null ||
                            editing !== null
                          }
                          onRemoved={(restoreRevision) => {
                            setRemoval({
                              purchaseId: purchase.id,
                              householdId: household.id,
                              restoreRevision,
                              restoreKey: makeIdempotencyKey(),
                            });
                            setRemovalError("");
                            onFiltersChange({ purchaseId: "" });
                            void refreshAfterRemoval();
                          }}
                        />
                      )}
                      {(purchase.recordedAdjustments ?? []).map((adjustment) => (
                        <div className="purchase-correction-entry" key={adjustment.id}>
                          <span>{adjustment.reason}</span>
                          <b>{formatYen(adjustment.amountDeltaYen)}</b>
                          <time dateTime={adjustment.occurredAt}>
                            {formatTokyoDateTimeLocal(adjustment.occurredAt).slice(0, 10)}
                          </time>
                        </div>
                      ))}
                      {(purchase.corrections ?? []).map((correction) => (
                        <div className="purchase-correction-entry" key={correction.id}>
                          <span>
                            {correction.__typename === "PurchaseItemCorrection"
                              ? "品目返品"
                              : "購入訂正"}
                          </span>
                          <b
                            className={
                              correction.amountDeltaYen < 0 ? "settlement-credit" : undefined
                            }
                          >
                            {formatYen(correction.amountDeltaYen)}
                          </b>
                          <small>{correction.reason}</small>
                        </div>
                      ))}
                      {correctionPages[purchase.id]?.loading && <small>訂正履歴を取得中</small>}
                      {(() => {
                        const correctionPage = correctionPages[purchase.id];
                        if (!correctionPage) return null;
                        return (
                          <>
                            {correctionPage.error && (
                              <>
                                <InlineError message={correctionPage.error} />
                                <button
                                  className="text-button"
                                  type="button"
                                  disabled={correctionPage.loading}
                                  onClick={() => void loadCorrections(purchase.id)}
                                >
                                  再試行
                                </button>
                              </>
                            )}
                            {correctionPage.hasNextPage && (
                              <button
                                className="text-button"
                                type="button"
                                disabled={correctionPage.loading}
                                onClick={() =>
                                  void loadCorrections(
                                    purchase.id,
                                    correctionPage.after ?? undefined,
                                  )
                                }
                              >
                                {correctionPage.loading ? "読み込み中" : "過去の訂正を読み込む"}
                              </button>
                            )}
                          </>
                        );
                      })()}
                      {!selectingPurchases &&
                        editing !== purchase.id &&
                        (selectingItems ||
                          (canSelectLedgerItems(purchase) && purchase.items.length > 0)) && (
                          <LedgerSelectionControls
                            active={selectingItems}
                            count={ledgerItemBulkEdit.selectedCount}
                            unit="品目"
                            label="品目をまとめて選択"
                            range={selectionMode?.range ?? false}
                            rangeAvailable={purchase.items.length > 1}
                            busy={bulkPending || purchaseBulkEdit.pending}
                            onToggle={() =>
                              onSelectionModeChange(
                                selectingItems ? null : { kind: "items", purchaseId: purchase.id },
                              )
                            }
                            onToggleRange={onSelectionRangeChange}
                            onClear={ledgerItemBulkEdit.clearSelection}
                          />
                        )}
                      {editing !== purchase.id &&
                        purchase.items.map((item) => (
                          <div
                            className={`expanded-item ${highlightedEvidenceItem === item.id ? "evidence-item-highlighted" : ""}`}
                            key={item.id}
                            data-selecting={selectingItems || undefined}
                          >
                            {selectingItems && canSelectLedgerItems(purchase) && (
                              <label className="ledger-item-select-control">
                                <input
                                  type="checkbox"
                                  aria-label={`${item.name}を選択`}
                                  checked={selectedItems.has(item.id)}
                                  onChange={(event) =>
                                    toggleSelection(
                                      `purchase:${purchase.id}`,
                                      purchase.items.map((visibleItem) => visibleItem.id),
                                      item.id,
                                      selectionMode.range ||
                                        (event.nativeEvent instanceof MouseEvent &&
                                          event.nativeEvent.shiftKey),
                                    )
                                  }
                                  disabled={bulkPending}
                                />
                              </label>
                            )}
                            <span className="expanded-item-name">
                              {item.name}
                              {purchase.recordedAdjustments?.some(
                                ({ cancelledItemId }) => cancelledItemId === item.id,
                              ) && <small> 取消済み</small>}
                            </span>
                            <span className="expanded-item-category">
                              {categories.find((category) => category.id === item.categoryId)
                                ?.label ?? "未分類"}
                            </span>
                            <b>{formatYen(item.amountYen)}</b>
                            <span className="expanded-item-allocation">
                              {purchase.payer
                                ? item.memberAllocations
                                    ?.map(({ memberId, amountYen }) => {
                                      const name =
                                        household.members.find(({ id }) => id === memberId)
                                          ?.displayName ?? "メンバー";
                                      return `${name} ${formatYen(amountYen)}`;
                                    })
                                    .join(" / ")
                                : item.allocations.length === 1 && item.allocations[0]
                                  ? item.allocations[0].poolName
                                  : item.allocations
                                      .map(
                                        (allocation) =>
                                          `${allocation.poolName} ${allocation.weight}`,
                                      )
                                      .join(" / ")}
                            </span>
                            {item.tags.length > 0 && (
                              <span className="item-tag-list">
                                {item.tags.map((tag) => (
                                  <i key={tag.id}>{tag.name}</i>
                                ))}
                              </span>
                            )}
                            {!purchase.payer &&
                              purchase.reviewStatus !== "REJECTED" &&
                              (correctionTarget?.purchaseId === purchase.id &&
                              correctionTarget.itemId === item.id ? (
                                <PurchaseCorrection
                                  householdId={household.id}
                                  accounts={household.accounts}
                                  purchase={purchase}
                                  item={item}
                                  onCancel={() => setCorrectionTarget(null)}
                                  onSaved={async () => {
                                    setCorrectionTarget(null);
                                    await refresh();
                                  }}
                                />
                              ) : (
                                <button
                                  className="text-button correction-trigger"
                                  type="button"
                                  aria-label={`${item.name}の返品を記録`}
                                  disabled={getRemainingRefundAmount(item) <= 0}
                                  onClick={() => startCorrection(purchase, item)}
                                >
                                  返品
                                </button>
                              ))}
                          </div>
                        ))}
                    </div>
                    <PurchaseEvidence
                      purchase={purchase}
                      members={household.members}
                      evidence={purchaseEvidence}
                      error={evidenceError}
                      highlightedItemId={highlightedEvidenceItem}
                      onHighlightItem={setHighlightedEvidenceItem}
                      memoEditingId={memoEditingId}
                      onMemoEditingChange={setMemoEditingId}
                      onMemoSaved={updateMemo}
                      onRationaleSaved={updateRationale}
                    />
                  </div>
                  {purchase.reviewStatus === "PENDING" && purchase.status !== "CLOSED" && (
                    <PurchaseReviewActions
                      purchase={purchase}
                      members={household.members}
                      disabled={
                        editing === purchase.id ||
                        editingPending === purchase.id ||
                        postingPurchase === purchase.id ||
                        purchaseBulkEdit.pending ||
                        bulkPending ||
                        memoEditingId !== null
                      }
                      onReviewed={refresh}
                      onDecisionSaved={(decision) => {
                        if (!inReviewQueue) return;
                        const index = pendingPurchases.findIndex(({ id }) => id === purchase.id);
                        setLastReview({
                          purchaseId: purchase.id,
                          nextId: pendingPurchases.at(index + 1)?.id,
                          decision,
                        });
                      }}
                      refreshError={refreshError}
                      refreshing={refreshing}
                    />
                  )}
                  {purchase.status === "DRAFT" &&
                    purchase.reviewStatus !== "PENDING" &&
                    purchase.reviewStatus !== "REJECTED" && (
                      <section className="ledger-purchase-actions">
                        <button
                          className="button button-primary"
                          type="button"
                          disabled={postingPurchase === purchase.id || memoEditingId !== null}
                          onClick={() => void postDraftPurchase(purchase)}
                        >
                          {postingPurchase === purchase.id ? "記録しています" : "支出に記録"}
                        </button>
                      </section>
                    )}
                </div>
              )}
            </div>
          ))
        )}
      </section>
      {subscriptionError && (
        <div className={styles.more}>
          <InlineError message={subscriptionError} />
          <button className="button button-soft" type="button" onClick={retrySubscription}>
            リアルタイム更新を再接続
          </button>
        </div>
      )}
    </>
  );
}
