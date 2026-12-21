import { ArrowLeft, Pencil } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { LedgerSearch } from "../model/ledger-search";
import type { LedgerSelectionProps } from "../model/ledger-selection-mode";

import { categoryOptions } from "../../../entities/household";
import { useHouseholdPurchases, usePurchaseById } from "../../../entities/purchase";
import {
  makeIdempotencyKey,
  type CategoryColors,
  type Household,
  type Purchase,
} from "../../../shared/api";
import { errorMessage, formatYen } from "../../../shared/lib";
import { CategoryColorLabel, InlineError, useConfirm } from "../../../shared/ui";
import { reviewPurchase } from "../api/review-purchase";
import { useLedgerItemBulkEdit } from "../model/ledger-item-bulk-edit";
import { usePurchaseBulkEdit } from "../model/purchase-bulk-edit";
import { getRemainingRefundAmount } from "../model/purchase-correction";
import { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";
import { usePurchaseEvidence } from "../model/use-purchase-evidence";
import { CorrectRecordedPurchaseForm } from "./correct-recorded-purchase-form";
import { EditPendingPurchaseForm } from "./edit-pending-purchase-form";
import { LedgerEditFeedback } from "./ledger-edit-feedback";
import { LedgerEditSurface } from "./ledger-edit-surface";
import { LedgerEmptyState } from "./ledger-empty-state";
import { LedgerItemBurden } from "./ledger-item-burden";
import { LedgerSelectionControls } from "./ledger-range-toggle";
import { PurchaseCorrection } from "./purchase-correction";
import { PurchaseCorrectionHistory } from "./purchase-correction-history";
import { PurchaseEditForm } from "./purchase-edit-form";
import { PurchaseEvidence } from "./purchase-evidence";
import { PurchaseItemEditor } from "./purchase-item-editor";
import { PurchaseOriginalAllocation, PurchaseOverview } from "./purchase-overview";
import { PurchaseRemovalAction } from "./purchase-removal-action";
import { PurchaseReviewActions } from "./purchase-review-actions";

import styles from "./ledger-search.module.css";

type PurchaseQueryState = ReturnType<typeof useHouseholdPurchases>;

function canEditPendingPurchase({ payer, status, reviewStatus }: Purchase) {
  return payer != null && status === "DRAFT" && reviewStatus === "PENDING";
}

function canEditLegacyPurchase({ payer, reviewStatus }: Purchase) {
  return !payer && reviewStatus !== "REJECTED";
}

export function LedgerPurchasesList({
  household,
  categoryColors,
  purchases,
  visibleSelectablePurchaseIds,
  filters,
  onFiltersChange,
  onClearFilters,
  onClearSearch,
  search,
  onReturnToItems,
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
  categoryColors?: CategoryColors;
  purchases: Purchase[];
  visibleSelectablePurchaseIds: string[];
  filters: LedgerSearch;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onClearFilters: () => void;
  onClearSearch: () => void;
  search: string;
  onReturnToItems?: () => void;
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
  const [pendingEditSaving, setPendingEditSaving] = useState(false);
  const editorButton = useRef<HTMLButtonElement>(null);
  const editSurfaceFocus = () =>
    editorButton.current?.isConnected ? editorButton.current : expandedToggle.current;

  const [adjusting, setAdjusting] = useState<string | null>(null);
  const [editingRecordedDirty, setEditingRecordedDirty] = useState(false);
  const [memoEditingId, setMemoEditingId] = useState<string | null>(null);
  const confirm = useConfirm();
  useEffect(() => {
    onUnsavedChanges?.(editingRecordedDirty || memoEditingId !== null);
    return () => onUnsavedChanges?.(false);
  }, [editingRecordedDirty, memoEditingId, onUnsavedChanges]);
  const discardRecordedEdit = async () => {
    if (pendingEditSaving) return false;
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
  const openedPurchase = purchases.find(({ id }) => id === expanded) ?? detachedPurchase;
  const openedId = openedPurchase?.id;
  const detachedId = detachedPurchase?.id;
  const {
    evidence: purchaseEvidence,
    error: evidenceError,
    retry: retryEvidence,
    updateMemo,
    updateRationale,
  } = usePurchaseEvidence(
    openedPurchase?.id ?? null,
    refreshing || memoEditingId !== null,
    openedPurchase?.hasEvidence,
  );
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
  }, [detachedId, expanded, expandedToggle, openedId]);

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
  const openPurchase = async (purchaseId: string, onChanged?: () => void) => {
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
    if (onChanged) onChanged();
    else onFiltersChange({ purchaseId });
  };

  const { pending: bulkPending, selectedItems, toggleSelection } = ledgerItemBulkEdit;
  const selectingPurchases = selectionMode?.kind === "purchases";
  const selectablePurchaseIds = new Set(visibleSelectablePurchaseIds);
  const selectingItems = selectionMode?.kind === "items";
  const renderPurchase = (purchase: Purchase, detached = false) => (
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
        selecting={!detached && selectingPurchases}
        selection={
          !detached && selectingPurchases && selectablePurchaseIds.has(purchase.id)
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
        action={
          expanded === purchase.id && purchase.payer && purchase.reviewStatus === "CONFIRMED" ? (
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
          ) : null
        }
      />
      {expanded === purchase.id && (
        <div className="expanded-items" id={`ledger-purchase-detail-${purchase.id}`}>
          {onReturnToItems && (
            <button
              className="text-button ledger-back-to-items"
              type="button"
              onClick={() => void openPurchase("", onReturnToItems)}
            >
              <ArrowLeft size={16} aria-hidden="true" />
              品目一覧に戻る
            </button>
          )}
          {!onReturnToItems && detachedId === purchase.id && (
            <button className="text-button" type="button" onClick={() => void openPurchase("")}>
              帳簿一覧に戻る
            </button>
          )}
          <div className="ledger-purchase-columns">
            <div className="ledger-purchase-items">
              <div className="ledger-purchase-detail-heading">
                <h3>
                  {purchase.recordedAdjustments?.length ? "登録時の品目" : "品目"}{" "}
                  <span>{purchase.items.length}品目</span>
                </h3>
                {(canEditPendingPurchase(purchase) || canEditLegacyPurchase(purchase)) && (
                  <button
                    className="icon-button ledger-detail-edit"
                    type="button"
                    aria-label="買い物を編集"
                    disabled={memoEditingId !== null}
                    onClick={(event) => {
                      editorButton.current = event.currentTarget;
                      if (canEditPendingPurchase(purchase)) setEditingPending(purchase.id);
                      else startEditing(purchase);
                    }}
                  >
                    <Pencil size={16} aria-hidden="true" />
                  </button>
                )}
              </div>
              {canEditPendingPurchase(purchase) && (
                <LedgerEditSurface
                  open={editingPending === purchase.id}
                  title="買い物を編集"
                  busy={pendingEditSaving}
                  dirty={editingRecordedDirty}
                  finalFocus={editSurfaceFocus}
                  requestClose={discardRecordedEdit}
                >
                  <EditPendingPurchaseForm
                    key={purchase.id}
                    household={household}
                    purchase={purchase}
                    linkedItems={
                      new Set(purchaseEvidence.flatMap(({ itemId }) => (itemId ? [itemId] : [])))
                    }
                    onDirty={() => setEditingRecordedDirty(true)}
                    onPendingChange={setPendingEditSaving}
                    onCancel={() => void discardRecordedEdit()}
                    onSaved={async () => {
                      setEditingRecordedDirty(false);
                      setEditingPending(null);
                      await refresh();
                    }}
                  />
                </LedgerEditSurface>
              )}
              <LedgerEditSurface
                open={editing === purchase.id && purchaseDraft !== null}
                title="買い物を編集"
                busy={purchaseSaveState === "saving"}
                dirty={purchaseSaveState === "unsaved" || purchaseSaveState === "conflict"}
                finalFocus={editSurfaceFocus}
                requestClose={cancelEditing}
              >
                <LedgerEditFeedback editor={purchaseEditor} />
                {purchaseDraft && (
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
                )}
              </LedgerEditSurface>
              {!selectingPurchases &&
                editing !== purchase.id &&
                (selectingItems ||
                  purchase.items.some(({ id }) => ledgerItemBulkEdit.selectionModes.has(id))) && (
                  <LedgerSelectionControls
                    active={selectingItems}
                    count={ledgerItemBulkEdit.selectedCount}
                    unit="品目"
                    label="品目をまとめて選択"
                    range={selectionMode?.range ?? false}
                    rangeAvailable={
                      purchase.items.filter(({ id }) => ledgerItemBulkEdit.selectionModes.has(id))
                        .length > 1
                    }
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
                    data-selected={selectedItems.has(item.id) || undefined}
                  >
                    {selectingItems && ledgerItemBulkEdit.selectionModes.has(item.id) && (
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
                      <CategoryColorLabel
                        categoryId={item.categoryId}
                        colors={categoryColors}
                        label={
                          categories.find(({ id }) => id === item.categoryId)?.label ?? "未分類"
                        }
                      />
                    </span>
                    <b className="expanded-item-amount">{formatYen(item.amountYen)}</b>
                    <span className="expanded-item-allocation">
                      <LedgerItemBurden
                        item={item}
                        members={household.members}
                        usesMemberBurden={Boolean(purchase.payer)}
                      />
                    </span>
                    {item.tags.length > 0 && (
                      <span className="item-tag-list">
                        {item.tags.map((tag) => (
                          <span key={tag.id}>{tag.name}</span>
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
              onRetry={retryEvidence}
              highlightedItemId={highlightedEvidenceItem}
              onHighlightItem={setHighlightedEvidenceItem}
              memoEditingId={memoEditingId}
              onMemoEditingChange={setMemoEditingId}
              onMemoSaved={updateMemo}
              onRationaleSaved={updateRationale}
            />
          </div>
          <PurchaseCorrectionHistory
            purchase={purchase}
            page={correctionPages[purchase.id]}
            load={(after) => void loadCorrections(purchase.id, after)}
          >
            <PurchaseOriginalAllocation purchase={purchase} members={household.members} />
          </PurchaseCorrectionHistory>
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
        </div>
      )}
    </div>
  );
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
      {detachedPurchase && (
        <section className="panel ledger-list" aria-label="リンク先の会計">
          {renderPurchase(detachedPurchase, true)}
        </section>
      )}
      <section
        ref={listRegion}
        aria-label="帳簿一覧"
        tabIndex={-1}
        className={
          purchases.length === 0 && !loadingFirstPage ? "ledger-list" : "panel ledger-list"
        }
      >
        {purchases.length === 0 && loadingFirstPage ? (
          <div className="skeleton-list">
            <i />
            <i />
            <i />
          </div>
        ) : purchases.length === 0 ? (
          <LedgerEmptyState
            noun="会計"
            search={search}
            hasFilters={filtersActive}
            onClearSearch={onClearSearch}
            onClearFilters={onClearFilters}
            inReviewQueue={inReviewQueue}
            onAdd={onAdd}
          />
        ) : (
          purchases.map((purchase) => renderPurchase(purchase))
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
