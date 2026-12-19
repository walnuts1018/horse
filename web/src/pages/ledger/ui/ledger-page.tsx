import { Plus } from "lucide-react";
import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";

import type { LedgerSelectionMode, LedgerSelectionTarget } from "../model/ledger-selection-mode";

import { useHouseholdPurchases } from "../../../entities/purchase";
import { readTags } from "../../../entities/tag";
import {
  type Household,
  type SourceKind,
  type Tag,
  type UnmatchedObservationState,
} from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { SwipeTabPanel } from "../../../shared/ui/swipe-tab-panel";
import { useBulkDeletePurchaseItemsMutation } from "../api/bulk-delete-purchase-items";
import { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";
import { useLedgerItemBulkEdit } from "../model/ledger-item-bulk-edit";
import { toPurchaseAmountVariables, type LedgerSearch } from "../model/ledger-search";
import { usePurchaseBulkEdit } from "../model/purchase-bulk-edit";
import { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";
import { LedgerConnectionFooter } from "./ledger-connection-footer";
import { LedgerFilters, ledgerViewTabs } from "./ledger-filters";
import { LedgerItemBulkActions } from "./ledger-item-bulk-actions";
import { LedgerItemsList } from "./ledger-items-list";
import { LedgerPurchasesList } from "./ledger-purchases-list";
import { ObservationLedger } from "./observation-ledger";
import { PurchaseBulkActions } from "./purchase-bulk-actions";
import { PurchaseMergeAction } from "./purchase-merge-action";

import "./ledger-page.css";

const nextMonth = (month: string) => {
  const [year = 0, monthNumber = 1] = month.split("-").map(Number);
  const serial = year * 12 + monthNumber;
  return `${Math.floor(serial / 12)}-${String((serial % 12) + 1).padStart(2, "0")}`;
};

export function LedgerPage({
  household,
  filters,
  onFiltersChange,
  onAdd,
  onUnsavedChanges,
}: {
  household: Household;
  filters: LedgerSearch;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onAdd: () => void;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const dirtySources = useRef(new Set<string>());
  const reportDirtySource = useCallback(
    (source: string, dirty: boolean) => {
      const sources = dirtySources.current;
      if (sources.has(source) === dirty) return;
      if (dirty) sources.add(source);
      else sources.delete(source);
      onUnsavedChanges(sources.size > 0);
    },
    [onUnsavedChanges],
  );
  const reportRecordedPurchaseDirty = useCallback(
    (dirty: boolean) => reportDirtySource("recorded-purchase", dirty),
    [reportDirtySource],
  );
  useEffect(() => {
    const sources = dirtySources.current;
    return () => {
      sources.clear();
      onUnsavedChanges(false);
    };
  }, [onUnsavedChanges]);
  const {
    recordMode,
    viewMode,
    search,
    fromMonth,
    toMonth,
    categoryFilter: rawCategoryFilter,
    payerFilter,
    allocationFilter,
    sourceFilter,
    pendingReasonFilter,
    poolFilter: rawPoolFilter,
    accountFilter: rawAccountFilter,
    tagFilter: rawTagFilter,
    originFilter,
    reviewStatusFilter,
    spendingScope,
    evidenceFilter,
    observationSourceFilter,
    observationStateFilter,
    minimumAmount,
    maximumAmount,
  } = filters;
  // タグ一覧は世帯ごとに保持し、読み込み完了までは検証に使わない
  const [tagsState, setTagsState] = useState<{
    householdId: string;
    tags: Tag[];
    loaded: boolean;
  }>(() => ({ householdId: household.id, tags: [], loaded: false }));
  const tags = tagsState.tags;
  const tagsLoaded = tagsState.householdId === household.id && tagsState.loaded;
  // 存在しない絞り込み条件は無効化してレンダー中に導出する(親の状態には書き戻さない)
  const categoryFilter =
    rawCategoryFilter &&
    rawCategoryFilter !== "__uncategorized" &&
    !spendingScope &&
    !household.categories.some((category) => category.id === rawCategoryFilter)
      ? ""
      : rawCategoryFilter;
  const poolFilter =
    rawPoolFilter && !household.pools.some((pool) => pool.id === rawPoolFilter)
      ? ""
      : rawPoolFilter;
  const accountFilter =
    rawAccountFilter && !household.accounts.some((account) => account.id === rawAccountFilter)
      ? ""
      : rawAccountFilter;
  const tagFilter =
    tagsLoaded && rawTagFilter && !tags.some((tag) => tag.id === rawTagFilter) ? "" : rawTagFilter;
  const validMember = (id: string) => household.members.some((member) => member.id === id);
  const payerMemberId = validMember(payerFilter) ? payerFilter : undefined;
  const allocationMemberId = validMember(allocationFilter) ? allocationFilter : undefined;
  const payerKind =
    payerFilter === "SHARED" || payerFilter === "UNKNOWN"
      ? payerFilter
      : payerMemberId
        ? "MEMBER"
        : undefined;
  const activePayer = payerKind ? payerFilter : "";
  const activeAllocation = allocationMemberId ?? "";
  const effectiveFilters = useMemo<LedgerSearch>(
    () => ({
      ...filters,
      categoryFilter,
      payerFilter: activePayer,
      allocationFilter: activeAllocation,
      poolFilter,
      accountFilter,
      tagFilter,
    }),
    [filters, categoryFilter, poolFilter, accountFilter, tagFilter, activePayer, activeAllocation],
  );
  const updateFilters = (updates: Partial<LedgerSearch>) => onFiltersChange(updates);
  // URLの検索語を先に反映し、新しいRelay結果を待つ間は直前の帳簿を残す。
  const deferredSearch = useDeferredValue(search);
  const searchUpdating = recordMode === "purchases" && search !== deferredSearch;
  const filtersActive = Boolean(
    deferredSearch ||
    fromMonth ||
    toMonth ||
    categoryFilter ||
    activePayer ||
    activeAllocation ||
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
    origin: recordMode === "purchases" ? originFilter || undefined : undefined,
    reviewStatus:
      recordMode === "purchases" && !spendingScope ? reviewStatusFilter || undefined : undefined,
    spendingScope: recordMode === "purchases" ? spendingScope || undefined : undefined,
    hasEvidence:
      recordMode === "purchases" && evidenceFilter !== "" ? evidenceFilter === "true" : undefined,
    search: recordMode === "purchases" ? deferredSearch || undefined : undefined,
    ...(recordMode === "purchases" && {
      payerKind,
      payerMemberId,
      allocationMemberId,
      sourceKind: sourceFilter || undefined,
      pendingReason: pendingReasonFilter || undefined,
    }),
    categoryId:
      recordMode === "purchases" && categoryFilter && categoryFilter !== "__uncategorized"
        ? categoryFilter
        : undefined,
    uncategorized:
      recordMode === "purchases" && categoryFilter === "__uncategorized" ? true : undefined,
    tagId: recordMode === "purchases" ? tagFilter || undefined : undefined,
    paymentAccountId: recordMode === "purchases" ? accountFilter || undefined : undefined,
    poolId: recordMode === "purchases" ? poolFilter || undefined : undefined,
    ...(recordMode === "purchases"
      ? toPurchaseAmountVariables({ minimumAmount, maximumAmount }, viewMode)
      : {}),
  });
  const selectionKey = JSON.stringify([
    household.id,
    recordMode,
    viewMode,
    search,
    fromMonth,
    toMonth,
    categoryFilter,
    activePayer,
    activeAllocation,
    sourceFilter,
    pendingReasonFilter,
    poolFilter,
    accountFilter,
    tagFilter,
    originFilter,
    reviewStatusFilter,
    spendingScope,
    evidenceFilter,
    observationSourceFilter,
    observationStateFilter,
    minimumAmount,
    maximumAmount,
  ]);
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
  const [mergedPurchase, setMergedPurchase] = useState<string>();
  const purchaseBulkEdit = usePurchaseBulkEdit({
    householdId: household.id,
    purchases,
    refresh,
    selectionKey,
  });
  const { mutate: deletePurchaseItems } = useBulkDeletePurchaseItemsMutation();
  const ledgerItemBulkEdit = useLedgerItemBulkEdit({
    householdId: household.id,
    purchases,
    refresh,
    deletePurchaseItems,
    selectionKey:
      viewMode === "purchases" ? JSON.stringify([selectionKey, filters.purchaseId]) : selectionKey,
  });
  const setBulkError = ledgerItemBulkEdit.setError;
  const purchaseEditor = useLedgerPurchaseEditor({
    household,
    refresh,
    onDirtyChange: (dirty) => reportDirtySource("purchase-editor", dirty),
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
  useEffect(() => {
    let active = true;
    void readTags(household.id)
      .then((result) => {
        if (!active) return;
        setTagsState({ householdId: household.id, tags: result, loaded: true });
      })
      .catch((reason) => {
        if (!active) return;
        setBulkError(errorMessage(reason));
        setTagsState((current) => ({
          ...current,
          householdId: household.id,
          loaded: true,
        }));
      });
    return () => {
      active = false;
    };
  }, [household.id, setBulkError]);
  const filteredItems = purchases.flatMap((purchase) =>
    purchase.items.map((item) => ({ purchase, item })),
  );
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
  const changeViewMode = (next: LedgerSearch["viewMode"]) => {
    if (recordMode === "purchases" && viewMode === next) return;
    changeSelectionMode(null);
    updateFilters({ recordMode: "purchases", viewMode: next });
  };
  return (
    <>
      <div className="page-heading ledger-page-heading">
        <h1>帳簿</h1>
        <button className="button button-primary" type="button" onClick={onAdd}>
          <Plus size={17} />
          買い物を追加
        </button>
      </div>
      <LedgerFilters
        household={household}
        filters={effectiveFilters}
        tags={tags}
        recordCount={
          searchUpdating
            ? "検索中…"
            : recordMode === "observations"
              ? ""
              : viewMode === "items"
                ? `${filteredItems.length}品目${purchases.length < totalCount ? "（読み込み済み）" : ""}`
                : purchases.length < totalCount
                  ? `${purchases.length} / ${totalCount}件`
                  : `${totalCount}件`
        }
        onFiltersChange={onFiltersChange}
        onViewModeChange={changeViewMode}
        onClearSelection={() => changeSelectionMode(null)}
      />
      <PurchaseBulkActions
        accounts={household.accounts}
        bulkEdit={purchaseBulkEdit}
        showSelectionControls={selectionMode?.kind === "purchases"}
        mergeAction={
          !editing && !correctionTarget && selectionMode?.kind === "purchases" ? (
            <PurchaseMergeAction
              key={selectionKey}
              household={household}
              selected={purchases.filter(({ id }) => purchaseBulkEdit.selectedPurchases.has(id))}
              onApplied={() => {
                setMergedPurchase(selectionKey);
                changeSelectionMode(null);
                refresh();
              }}
            />
          ) : null
        }
      />
      {mergedPurchase === selectionKey && <output>会計を1件に統合しました。</output>}
      <LedgerItemBulkActions
        edit={ledgerItemBulkEdit}
        household={household}
        catalog={catalog}
        availableTags={tags}
        disabled={editing !== null || Boolean(correctionTarget)}
        showSelectionControls={selectionMode?.kind === "items"}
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
      <div aria-busy={searchUpdating} inert={searchUpdating}>
        <SwipeTabPanel
          tabs={ledgerViewTabs}
          activeTab={viewMode}
          enabled={recordMode === "purchases"}
          onTabChange={changeViewMode}
        >
          {recordMode === "observations" && (
            <ObservationLedgerData
              household={household}
              from={fromMonth || undefined}
              to={toMonth || undefined}
              sourceKind={observationSourceFilter || undefined}
              state={observationStateFilter || undefined}
              onUnsavedChanges={(dirty) => reportDirtySource("observations", dirty)}
            />
          )}
          {recordMode === "purchases" && viewMode === "items" && (
            <LedgerItemsList
              {...selectionProps}
              household={household}
              purchases={purchases}
              editor={purchaseEditor}
              bulkEdit={ledgerItemBulkEdit}
              loadingMore={loadingMore}
              moreError={moreError ?? ""}
              hasNextPage={hasNextPage}
              updateFilters={updateFilters}
              setHighlightedEvidenceItem={setHighlightedEvidenceItem}
            />
          )}
          {recordMode === "purchases" && viewMode === "purchases" && (
            <LedgerPurchasesList
              {...selectionProps}
              household={household}
              purchases={purchases}
              filters={filters}
              onFiltersChange={onFiltersChange}
              purchaseBulkEdit={purchaseBulkEdit}
              ledgerItemBulkEdit={ledgerItemBulkEdit}
              purchaseEditor={purchaseEditor}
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
              onUnsavedChanges={reportRecordedPurchaseDirty}
            />
          )}
        </SwipeTabPanel>
        {recordMode === "purchases" && (
          <LedgerConnectionFooter
            hasNextPage={hasNextPage}
            cursor={pageCursor}
            busy={loadingMore || refreshing || searchUpdating}
            error={moreError ?? ""}
            loadMore={loadMore}
            refresh={refresh}
          />
        )}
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
