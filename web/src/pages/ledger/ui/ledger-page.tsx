import { useQuery } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Household, Tag } from "../../../shared/api";
import type { LedgerSearch } from "../model/ledger-search";

import { readTags } from "../../../entities/tag";
import { categoryColorQuery } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError, LoadingState, RetryBoundary } from "../../../shared/ui";
import { defaultLedgerFilters, serializeLedgerSearch } from "../model/ledger-search";
import { LedgerFilters } from "./ledger-filters";
import { LedgerResults } from "./ledger-results";

import "./ledger-page.css";

type LedgerPageProps = {
  household: Household;
  filters: LedgerSearch;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onAdd: () => void;
  onUnsavedChanges: (unsaved: boolean) => void;
};

export function LedgerPage(props: LedgerPageProps) {
  // 世帯を切り替えた直後に、前の世帯の検索入力や遅延中の結果を表示しない。
  return <LedgerContents key={props.household.id} {...props} />;
}

function LedgerContents({
  household,
  filters,
  onFiltersChange,
  onAdd,
  onUnsavedChanges,
}: LedgerPageProps) {
  const { data: categoryColors } = useQuery(
    categoryColorQuery(household.id, filters.recordMode === "purchases"),
  );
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
  useEffect(() => {
    const sources = dirtySources.current;
    return () => {
      sources.clear();
      onUnsavedChanges(false);
    };
  }, [onUnsavedChanges]);
  const {
    categoryFilter: rawCategoryFilter,
    payerFilter,
    allocationFilter,
    poolFilter: rawPoolFilter,
    accountFilter: rawAccountFilter,
    tagFilter: rawTagFilter,
    spendingScope,
  } = filters;
  // タグの取得前にURLの条件を無効と判定すると絞り込みが変わるため、成功時だけ検証する。
  const [tagsState, setTagsState] = useState<{
    tags: Tag[];
    loaded: boolean;
    error?: string;
  }>({ tags: [], loaded: false });
  const tags = tagsState.tags;
  const tagsLoaded = tagsState.loaded;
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
  const activePayer =
    payerFilter === "SHARED" || payerFilter === "UNKNOWN" ? payerFilter : (payerMemberId ?? "");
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

  useEffect(() => {
    let active = true;
    void readTags(household.id)
      .then((result) => {
        if (active) setTagsState({ tags: result, loaded: true });
      })
      .catch((reason) => {
        if (active) {
          setTagsState({
            tags: [],
            loaded: false,
            error: errorMessage(reason),
          });
        }
      });
    return () => {
      active = false;
    };
  }, [household.id]);
  const filterButton = useRef<HTMLButtonElement>(null);
  const clearFilters = useCallback(() => {
    const { search: _, ...criteria } = defaultLedgerFilters;
    onFiltersChange(criteria);
    filterButton.current?.focus();
  }, [onFiltersChange]);
  const changeViewMode = useCallback(
    (viewMode: LedgerSearch["viewMode"]) => onFiltersChange({ recordMode: "purchases", viewMode }),
    [onFiltersChange],
  );
  const reportRecordedPurchaseDirty = useCallback(
    (dirty: boolean) => reportDirtySource("recorded-purchase", dirty),
    [reportDirtySource],
  );
  const reportPurchaseEditorDirty = useCallback(
    (dirty: boolean) => reportDirtySource("purchase-editor", dirty),
    [reportDirtySource],
  );
  const reportObservationsDirty = useCallback(
    (dirty: boolean) => reportDirtySource("observations", dirty),
    [reportDirtySource],
  );
  const resultsKey = JSON.stringify(serializeLedgerSearch({ ...effectiveFilters, purchaseId: "" }));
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
        categoryColors={categoryColors}
        filters={effectiveFilters}
        tags={tags}
        onFiltersChange={onFiltersChange}
        onClearFilters={clearFilters}
        disclosureButton={filterButton}
        onViewModeChange={changeViewMode}
      />
      {tagsState.error && <InlineError message={tagsState.error} />}
      <RetryBoundary
        className="panel route-error"
        message="帳簿の一覧を読み込めませんでした"
        resetKey={resultsKey}
      >
        {(fetchKey) => (
          <Suspense fallback={<LoadingState label="帳簿を読み込んでいます" compact />}>
            <LedgerResults
              household={household}
              categoryColors={categoryColors}
              filters={effectiveFilters}
              tags={tags}
              fetchKey={fetchKey}
              onFiltersChange={onFiltersChange}
              onClearFilters={clearFilters}
              onViewModeChange={changeViewMode}
              onAdd={onAdd}
              onRecordedPurchaseDirty={reportRecordedPurchaseDirty}
              onPurchaseEditorDirty={reportPurchaseEditorDirty}
              onObservationsDirty={reportObservationsDirty}
            />
          </Suspense>
        )}
      </RetryBoundary>
    </>
  );
}
