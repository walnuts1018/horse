import { useDeferredValue, useState } from "react";

import type { Household, SourceKind, Tag, UnmatchedObservationState } from "../../../shared/api";

import { useHouseholdPurchases, usePurchaseById } from "../../../entities/purchase";
import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { SwipeTabPanel } from "../../../shared/ui/swipe-tab-panel";
import { useBulkDeletePurchaseItemsMutation } from "../api/bulk-delete-purchase-items";
import { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";
import { useLedgerItemBulkEdit } from "../model/ledger-item-bulk-edit";
import {
  serializeLedgerSearch,
  toPurchaseAmountVariables,
  type LedgerSearch,
} from "../model/ledger-search";
import {
  purchaseSelectionAction,
  type LedgerSelectionMode,
  type LedgerSelectionTarget,
} from "../model/ledger-selection-mode";
import { usePurchaseBulkEdit } from "../model/purchase-bulk-edit";
import { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";
import { LedgerConnectionFooter } from "./ledger-connection-footer";
import { ledgerViewTabs } from "./ledger-filters";
import { LedgerItemBulkActions } from "./ledger-item-bulk-actions";
import { LedgerItemsList } from "./ledger-items-list";
import { LedgerPurchasesList } from "./ledger-purchases-list";
import { LedgerSelectionControls } from "./ledger-range-toggle";
import { ObservationLedger } from "./observation-ledger";
import { PurchaseBulkActions } from "./purchase-bulk-actions";
import { PurchaseBulkCorrectionsAction } from "./purchase-bulk-corrections-action";
import { PurchaseBulkTimeAction } from "./purchase-bulk-time-action";
import { PurchaseMergeAction } from "./purchase-merge-action";

const nextMonth = (month: string) => {
  const [year = 0, monthNumber = 1] = month.split("-").map(Number);
  const serial = year * 12 + monthNumber;
  return `${Math.floor(serial / 12)}-${String((serial % 12) + 1).padStart(2, "0")}`;
};

type LedgerResultsProps = {
  household: Household;
  filters: LedgerSearch;
  tags: Tag[];
  fetchKey: number;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onClearFilters: () => void;
  onViewModeChange: (viewMode: LedgerSearch["viewMode"]) => void;
  onAdd: () => void;
  onRecordedPurchaseDirty: (dirty: boolean) => void;
  onPurchaseEditorDirty: (dirty: boolean) => void;
  onObservationsDirty: (dirty: boolean) => void;
};

export function LedgerResults({ onObservationsDirty, ...props }: LedgerResultsProps) {
  const { household, filters } = props;
  if (filters.recordMode === "observations") {
    return (
      <ObservationLedgerData
        household={household}
        from={filters.fromMonth || undefined}
        to={filters.toMonth || undefined}
        sourceKind={filters.observationSourceFilter || undefined}
        state={filters.observationStateFilter || undefined}
        onUnsavedChanges={onObservationsDirty}
      />
    );
  }
  return <LedgerPurchaseResults {...props} />;
}

function LedgerPurchaseResults({
  household,
  filters,
  tags,
  fetchKey,
  onFiltersChange,
  onClearFilters,
  onViewModeChange,
  onAdd,
  onRecordedPurchaseDirty,
  onPurchaseEditorDirty,
}: Omit<LedgerResultsProps, "onObservationsDirty">) {
  const {
    viewMode,
    search,
    fromMonth,
    toMonth,
    categoryFilter,
    merchantFilter,
    payerFilter,
    allocationFilter,
    sourceFilter,
    pendingReasonFilter,
    poolFilter,
    accountFilter,
    tagFilter,
    originFilter,
    reviewStatusFilter,
    spendingScope,
    evidenceFilter,
    minimumAmount,
    maximumAmount,
  } = filters;
  const payerKind =
    payerFilter === "SHARED" || payerFilter === "UNKNOWN"
      ? payerFilter
      : payerFilter
        ? "MEMBER"
        : undefined;
  const deferredSearch = useDeferredValue(search);
  // 詳細のダイアログは一覧のDOM外に表示されるため、検索待ちの操作無効化は一覧表示だけで使う。
  const displayedSearch = filters.purchaseId ? search : deferredSearch;
  const searchUpdating = search !== displayedSearch;
  const filtersActive = Boolean(
    displayedSearch ||
    fromMonth ||
    toMonth ||
    categoryFilter ||
    merchantFilter !== undefined ||
    payerFilter ||
    allocationFilter ||
    sourceFilter ||
    pendingReasonFilter ||
    poolFilter ||
    accountFilter ||
    tagFilter ||
    originFilter ||
    reviewStatusFilter ||
    spendingScope ||
    evidenceFilter ||
    minimumAmount ||
    maximumAmount,
  );
  const {
    purchases,
    loadingMore,
    moreError,
    refreshError,
    refreshing,
    subscriptionError,
    retrySubscription,
    hasNextPage,
    pageCursor,
    totalCount,
    correctionPages,
    loadCorrections,
    loadMore,
    refresh,
  } = useHouseholdPurchases(household.id, 100, {
    from: fromMonth ? `${fromMonth}-01T00:00:00+09:00` : undefined,
    to: toMonth ? `${nextMonth(toMonth)}-01T00:00:00+09:00` : undefined,
    origin: originFilter || undefined,
    reviewStatus: spendingScope ? undefined : reviewStatusFilter || undefined,
    spendingScope: spendingScope || undefined,
    hasEvidence: evidenceFilter === "" ? undefined : evidenceFilter === "true",
    search: displayedSearch || undefined,
    reportingMerchant: merchantFilter,
    fetchKey,
    payerKind,
    payerMemberId: payerKind === "MEMBER" ? payerFilter : undefined,
    allocationMemberId: allocationFilter || undefined,
    sourceKind: sourceFilter || undefined,
    pendingReason: pendingReasonFilter || undefined,
    categoryId: categoryFilter && categoryFilter !== "__uncategorized" ? categoryFilter : undefined,
    uncategorized: categoryFilter === "__uncategorized" ? true : undefined,
    tagId: tagFilter || undefined,
    paymentAccountId: accountFilter || undefined,
    poolId: poolFilter || undefined,
    ...toPurchaseAmountVariables(filters, viewMode),
  });
  const linkedPurchase = usePurchaseById(
    household.id,
    viewMode === "purchases" &&
      filters.purchaseId &&
      !purchases.some(({ id }) => id === filters.purchaseId)
      ? filters.purchaseId
      : null,
    refreshing,
  );
  const selectionKey = JSON.stringify(serializeLedgerSearch({ ...filters, purchaseId: "" }));
  const [selectionSession, setSelectionSession] = useState<{
    scope: string;
    mode: LedgerSelectionMode;
  } | null>(null);
  const selectionMode =
    selectionSession?.scope === selectionKey &&
    (selectionSession.mode.kind === "purchases" ||
      !selectionSession.mode.purchaseId ||
      selectionSession.mode.purchaseId === filters.purchaseId)
      ? selectionSession.mode
      : null;
  if (selectionSession && !selectionMode) setSelectionSession(null);
  const [bulkOutcome, setBulkOutcome] = useState<{ scope: string; message: string }>();
  const purchaseBulkEdit = usePurchaseBulkEdit({
    householdId: household.id,
    purchases,
    refresh,
    selectionKey,
  });
  const { mutate: deletePurchaseItems } = useBulkDeletePurchaseItemsMutation();
  const ledgerItemBulkEdit = useLedgerItemBulkEdit({
    householdId: household.id,
    purchases: linkedPurchase.purchase ? [linkedPurchase.purchase, ...purchases] : purchases,
    refresh,
    deletePurchaseItems,
    selectionKey:
      viewMode === "purchases" ? JSON.stringify([selectionKey, filters.purchaseId]) : selectionKey,
  });
  const purchaseEditor = useLedgerPurchaseEditor({
    household,
    refresh,
    onDirtyChange: onPurchaseEditorDirty,
  });
  const {
    catalog,
    conflict,
    correctionTarget,
    editError,
    editing,
    purchaseSaveState,
    setEditError,
  } = purchaseEditor;
  const [highlightedEvidenceItem, setHighlightedEvidenceItem] = useState<string | null>(null);
  const changeSelectionMode = (target: LedgerSelectionTarget | null) => {
    ledgerItemBulkEdit.clearSelection();
    purchaseBulkEdit.clearSelection();
    ledgerItemBulkEdit.resetDraft();
    purchaseBulkEdit.resetDraft();
    setSelectionSession(target ? { scope: selectionKey, mode: { ...target, range: false } } : null);
  };
  const toggleSelectionRange = () => {
    setSelectionSession((current) =>
      current ? { ...current, mode: { ...current.mode, range: !current.mode.range } } : null,
    );
  };
  const selectionProps = {
    selectionMode,
    onSelectionModeChange: changeSelectionMode,
    onSelectionRangeChange: toggleSelectionRange,
  };
  const selectedPurchases = purchases.filter(({ id }) =>
    purchaseBulkEdit.selectedPurchases.has(id),
  );
  const selectedAction = selectedPurchases[0] && purchaseSelectionAction(selectedPurchases[0]);
  const selectablePurchaseIds = purchases.flatMap((purchase) => {
    const action = purchaseSelectionAction(purchase);
    return action && (!selectedAction || action === selectedAction) ? [purchase.id] : [];
  });
  const showingItems = viewMode === "items";
  const selecting = selectionMode?.kind === (showingItems ? "items" : "purchases");
  const selectableCount = showingItems
    ? ledgerItemBulkEdit.selectionModes.size
    : selectablePurchaseIds.length;
  const showSelection =
    (showingItems || selectionMode?.kind !== "items") && (selecting || selectableCount > 0);
  const selectionEdit = showingItems ? ledgerItemBulkEdit : purchaseBulkEdit;
  const finishRecordedAction = (message: string) => {
    setBulkOutcome({ scope: selectionKey, message });
    changeSelectionMode(null);
    refresh();
  };
  const recordCount =
    viewMode === "items"
      ? `${purchases.reduce((count, purchase) => count + purchase.items.length, 0)}品目${purchases.length < totalCount ? "（読み込み済み）" : ""}`
      : purchases.length < totalCount
        ? `${purchases.length} / ${totalCount}件`
        : `${totalCount}件`;
  return (
    <>
      <LedgerSelectionControls
        summary={searchUpdating ? "検索中…" : recordCount}
        showToggle={showSelection}
        active={selecting && showSelection}
        count={selectionEdit.selectedCount}
        unit={showingItems ? "品目" : "件"}
        range={selectionMode?.range ?? false}
        rangeAvailable={selectableCount > 1}
        busy={
          searchUpdating ||
          ledgerItemBulkEdit.pending ||
          (!showingItems && purchaseBulkEdit.pending)
        }
        onToggle={() =>
          changeSelectionMode(selecting ? null : { kind: showingItems ? "items" : "purchases" })
        }
        onToggleRange={toggleSelectionRange}
        onClear={selectionEdit.clearSelection}
      />
      <div aria-busy={searchUpdating} inert={searchUpdating}>
        <PurchaseBulkActions
          accounts={household.accounts}
          bulkEdit={purchaseBulkEdit}
          showSelectionControls={!searchUpdating && selectionMode?.kind === "purchases"}
          recordedActions={
            !editing && !correctionTarget && selectionMode?.kind === "purchases" ? (
              <>
                <PurchaseMergeAction
                  key={selectionKey}
                  household={household}
                  selected={selectedPurchases}
                  onApplied={() => finishRecordedAction("会計を1件に統合しました。")}
                />
                <PurchaseBulkTimeAction
                  key={`time:${selectionKey}`}
                  householdId={household.id}
                  selected={selectedPurchases}
                  onApplied={(count) =>
                    finishRecordedAction(`${count}件の会計の時刻を訂正しました。`)
                  }
                />
                <PurchaseBulkCorrectionsAction
                  key={`fields:${selectionKey}`}
                  household={household}
                  selected={selectedPurchases}
                  onApplied={(count) => finishRecordedAction(`${count}件の会計を訂正しました。`)}
                />
              </>
            ) : null
          }
        />
        {bulkOutcome?.scope === selectionKey && <output>{bulkOutcome.message}</output>}
        <LedgerItemBulkActions
          edit={ledgerItemBulkEdit}
          household={household}
          catalog={catalog}
          availableTags={tags}
          disabled={editing !== null || Boolean(correctionTarget)}
          showSelectionControls={!searchUpdating && selectionMode?.kind === "items"}
        />
        {editError && <InlineError message={editError} />}
        {conflict && (
          <section className="panel conflict-panel" aria-live="polite">
            <div>
              <b>{conflict.label}が別の更新を受けています</b>
              <span>あなたの変更: {conflict.localValue}</span>
              <span>最新の記録: {conflict.serverValue}</span>
            </div>
            <div className="conflict-actions">
              <button
                className="button button-soft"
                type="button"
                disabled={purchaseSaveState === "saving"}
                onClick={() => void conflict.discard()}
              >
                最新の記録を使う
              </button>
              <button
                className="button button-primary"
                type="button"
                disabled={purchaseSaveState === "saving"}
                onClick={() =>
                  void conflict.retry().catch((reason) => setEditError(errorMessage(reason)))
                }
              >
                自分の変更を再適用
              </button>
            </div>
          </section>
        )}
        <SwipeTabPanel
          tabs={ledgerViewTabs}
          activeTab={viewMode}
          enabled={!searchUpdating}
          onTabChange={onViewModeChange}
        >
          {viewMode === "items" && (
            <LedgerItemsList
              {...selectionProps}
              household={household}
              purchases={purchases}
              editor={purchaseEditor}
              bulkEdit={ledgerItemBulkEdit}
              loadingMore={loadingMore}
              moreError={moreError ?? ""}
              hasNextPage={hasNextPage}
              filtersActive={filtersActive}
              onClearFilters={onClearFilters}
              onAdd={onAdd}
              updateFilters={onFiltersChange}
              setHighlightedEvidenceItem={setHighlightedEvidenceItem}
            />
          )}
          {viewMode === "purchases" && (
            <LedgerPurchasesList
              {...selectionProps}
              household={household}
              purchases={purchases}
              visibleSelectablePurchaseIds={selectablePurchaseIds}
              filters={filters}
              onFiltersChange={onFiltersChange}
              onClearFilters={onClearFilters}
              purchaseBulkEdit={purchaseBulkEdit}
              ledgerItemBulkEdit={ledgerItemBulkEdit}
              purchaseEditor={purchaseEditor}
              linkedPurchase={linkedPurchase}
              correctionPages={correctionPages}
              loadCorrections={loadCorrections}
              refresh={refresh}
              refreshError={refreshError}
              refreshing={refreshing}
              subscriptionError={subscriptionError}
              retrySubscription={retrySubscription}
              highlightedEvidenceItem={highlightedEvidenceItem}
              setHighlightedEvidenceItem={setHighlightedEvidenceItem}
              filtersActive={filtersActive}
              loadingMore={loadingMore}
              moreError={moreError ?? ""}
              hasNextPage={hasNextPage}
              onAdd={onAdd}
              onUnsavedChanges={onRecordedPurchaseDirty}
            />
          )}
        </SwipeTabPanel>
        <LedgerConnectionFooter
          hasNextPage={hasNextPage}
          cursor={pageCursor}
          busy={loadingMore || refreshing || searchUpdating}
          error={moreError ?? ""}
          loadMore={loadMore}
          refresh={refresh}
        />
      </div>
    </>
  );
}

function ObservationLedgerData({
  household,
  from,
  to,
  sourceKind,
  state,
  onUnsavedChanges,
}: {
  household: Household;
  from?: string;
  to?: string;
  sourceKind?: SourceKind;
  state?: UnmatchedObservationState;
  onUnsavedChanges: (dirty: boolean) => void;
}) {
  const unmatched = useUnmatchedObservations(household.id, {
    from,
    to,
    sourceKind,
    state,
  });
  return (
    <ObservationLedger
      household={household}
      unmatched={unmatched}
      onUnsavedChanges={onUnsavedChanges}
    />
  );
}
