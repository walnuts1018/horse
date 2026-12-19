import { Dialog } from "@base-ui/react/dialog";
import { Search, SlidersHorizontal, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import type { Household, Tag } from "../../../shared/api";

import { isOneOf } from "../../../shared/lib";
import {
  getLedgerMonthPresetRange,
  parseLedgerSearch,
  pendingReasonLabels,
  sourceLabels,
  type LedgerMonthPreset,
  type LedgerSearch,
} from "../model/ledger-search";

import styles from "./ledger-search.module.css";

const selectionFilterKeys = [
  "recordMode",
  "viewMode",
  "search",
  "fromMonth",
  "toMonth",
  "categoryFilter",
  "payerFilter",
  "allocationFilter",
  "sourceFilter",
  "pendingReasonFilter",
  "poolFilter",
  "accountFilter",
  "tagFilter",
  "originFilter",
  "reviewStatusFilter",
  "spendingScope",
  "evidenceFilter",
  "observationSourceFilter",
  "observationStateFilter",
  "minimumAmount",
  "maximumAmount",
] as const satisfies ReadonlyArray<keyof LedgerSearch>;

export const ledgerViewTabs = ["purchases", "items"] as const;
const ledgerViewLabels = {
  purchases: "購入",
  items: "品目",
} satisfies Record<LedgerSearch["viewMode"], string>;

export function LedgerFilters({
  household,
  filters,
  tags,
  recordCount,
  onFiltersChange,
  onViewModeChange,
  onClearSelection,
}: {
  household: Household;
  filters: LedgerSearch;
  tags: Tag[];
  recordCount: string;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onViewModeChange: (mode: LedgerSearch["viewMode"]) => void;
  onClearSelection: () => void;
}) {
  const updateFilters = (updates: Partial<LedgerSearch>) => {
    if (selectionFilterKeys.some((key) => key in updates && filters[key] !== updates[key])) {
      onClearSelection();
    }
    onFiltersChange(updates);
  };
  const [searchInput, setSearchInput] = useState({
    source: filters.search,
    value: filters.search,
    submitted: null as string | null,
  });
  const localNavigation = searchInput.submitted === filters.search;
  if (searchInput.source !== filters.search) {
    setSearchInput({
      source: filters.search,
      value: localNavigation ? searchInput.value : filters.search,
      submitted: null,
    });
  }
  const searchDraft =
    searchInput.source === filters.search || localNavigation ? searchInput.value : filters.search;
  const searchTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingSearch = useRef<string | null>(null);
  const submittedSearch = useRef<string | null>(null);
  const searchComposing = useRef(false);
  const {
    recordMode,
    viewMode,
    search,
    fromMonth,
    toMonth,
    categoryFilter,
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
    observationSourceFilter,
    observationStateFilter,
    minimumAmount,
    maximumAmount,
  } = filters;

  useEffect(() => {
    const acknowledgedSubmission = submittedSearch.current === search;
    submittedSearch.current = null;
    if (acknowledgedSubmission) return;
    pendingSearch.current = null;
    searchComposing.current = false;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
  }, [search]);

  useEffect(
    () => () => {
      if (searchTimer.current) clearTimeout(searchTimer.current);
    },
    [],
  );

  const commitSearch = (value: string) => {
    if (value === search) return;
    submittedSearch.current = value;
    setSearchInput((current) => ({ ...current, submitted: value }));
    updateFilters({ search: value });
  };

  const flushSearch = () => {
    if (searchComposing.current) return;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
    const nextSearch = pendingSearch.current;
    pendingSearch.current = null;
    if (nextSearch !== null) commitSearch(nextSearch);
  };

  const resetSearchDraft = () => {
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
    pendingSearch.current = null;
    submittedSearch.current = "";
    searchComposing.current = false;
    setSearchInput({ source: search, value: "", submitted: "" });
  };

  const changeSearch = (value: string) => {
    setSearchInput((current) => ({ ...current, value }));
    if (searchComposing.current) return;
    pendingSearch.current = value;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = setTimeout(flushSearch, 300);
  };

  const [filtersOpen, setFiltersOpen] = useState(false);
  const [filterEdits, setFilterEdits] = useState<Partial<LedgerSearch>>({});
  const rangeErrorId = useId();
  const disclosureButton = useRef<HTMLButtonElement>(null);
  const dialogTitle = useRef<HTMLHeadingElement>(null);
  const draft = { ...filters, ...filterEdits };
  const stageFilters = (updates: Partial<LedgerSearch>) =>
    setFilterEdits((current) => ({ ...current, ...updates }));
  const invalidMonths = Boolean(
    draft.fromMonth && draft.toMonth && draft.fromMonth > draft.toMonth,
  );
  const invalidAmounts =
    recordMode === "purchases" &&
    Boolean(
      draft.minimumAmount &&
      draft.maximumAmount &&
      Number(draft.minimumAmount) > Number(draft.maximumAmount),
    );
  const rangeError = invalidMonths
    ? "終了月は開始月以降にしてください"
    : invalidAmounts
      ? "上限は下限以上にしてください"
      : "";
  const displayedMode = recordMode === "observations" ? recordMode : viewMode;
  const monthPresets: { key: LedgerMonthPreset; label: string }[] = [
    { key: "thisMonth", label: "今月" },
    { key: "lastMonth", label: "先月" },
    { key: "lastThreeMonths", label: "過去3か月" },
  ];
  const activeMonthPreset = monthPresets.find(({ key }) => {
    const range = getLedgerMonthPresetRange(key);
    return draft.fromMonth === range.fromMonth && draft.toMonth === range.toMonth;
  })?.key;
  const activeFilters: { label: string; updates: Partial<LedgerSearch> }[] = [];
  const addActiveFilter = (label: string, updates: Partial<LedgerSearch>) =>
    activeFilters.push({ label, updates });

  if (fromMonth) addActiveFilter(`開始: ${fromMonth}`, { fromMonth: "" });
  if (toMonth) addActiveFilter(`終了: ${toMonth}`, { toMonth: "" });
  if (recordMode === "purchases") {
    if (search) addActiveFilter(`検索: ${search}`, { search: "" });
    if (categoryFilter) {
      const categoryName =
        categoryFilter === "__uncategorized"
          ? "未分類"
          : (household.categories.find((category) => category.id === categoryFilter)?.name ??
            "カテゴリ");
      addActiveFilter(`カテゴリ: ${categoryName}`, { categoryFilter: "" });
    }
    const memberName = (id: string) =>
      household.members.find((member) => member.id === id)?.displayName;
    if (payerFilter) {
      const names: Record<string, string> = { SHARED: "共用", UNKNOWN: "未確認" };
      addActiveFilter(`支払い元: ${names[payerFilter] ?? memberName(payerFilter) ?? "メンバー"}`, {
        payerFilter: "",
      });
    }
    if (allocationFilter) {
      addActiveFilter(`負担した人: ${memberName(allocationFilter) ?? "メンバー"}`, {
        allocationFilter: "",
      });
    }
    if (sourceFilter) addActiveFilter(sourceLabels[sourceFilter], { sourceFilter: "" });
    if (pendingReasonFilter)
      addActiveFilter(pendingReasonLabels[pendingReasonFilter], { pendingReasonFilter: "" });
    if (poolFilter) {
      const poolName = household.pools.find((pool) => pool.id === poolFilter)?.name ?? "負担先";
      addActiveFilter(`負担先: ${poolName}`, { poolFilter: "" });
    }
    if (accountFilter) {
      const accountName =
        household.accounts.find((account) => account.id === accountFilter)?.name ?? "決済元";
      addActiveFilter(`決済元: ${accountName}`, { accountFilter: "" });
    }
    if (tagFilter) {
      const tagName = tags.find((tag) => tag.id === tagFilter)?.name ?? "タグ";
      addActiveFilter(`タグ: ${tagName}`, { tagFilter: "" });
    }
    if (originFilter) {
      const originName = { AI: "AI入力", MANUAL: "手入力", UNKNOWN: "不明" }[originFilter];
      addActiveFilter(`入力元: ${originName}`, { originFilter: "" });
    }
    if (spendingScope) {
      addActiveFilter(spendingScope === "CONFIRMED" ? "確定のみ" : "未確認を含む", {
        spendingScope: "",
      });
    } else if (reviewStatusFilter) {
      const statusName = {
        PENDING: "未確認",
        CONFIRMED: "確定",
        REJECTED: "却下",
        DELETED: "削除済み",
      }[reviewStatusFilter];
      addActiveFilter(`確認: ${statusName}`, { reviewStatusFilter: "" });
    }
    if (evidenceFilter) {
      addActiveFilter(`原本: ${evidenceFilter === "true" ? "あり" : "なし"}`, {
        evidenceFilter: "",
      });
    }
    if (minimumAmount) {
      addActiveFilter(`最低額: ${minimumAmount}円`, { minimumAmount: "" });
    }
    if (maximumAmount) {
      addActiveFilter(`最高額: ${maximumAmount}円`, { maximumAmount: "" });
    }
  } else {
    if (observationStateFilter !== "UNMATCHED") {
      const stateName = observationStateFilter === "CONFIRMED" ? "照合済み" : "すべて";
      addActiveFilter(`状態: ${stateName}`, { observationStateFilter: "UNMATCHED" });
    }
    if (observationSourceFilter) {
      const sourceName = {
        RECEIPT: "レシート",
        ORDER: "注文",
        EMAIL: "メール",
        CARD: "カード",
        BANK: "銀行",
      }[observationSourceFilter];
      addActiveFilter(`入力元: ${sourceName}`, { observationSourceFilter: "" });
    }
  }

  return (
    <>
      <div className={styles.toolbar}>
        <fieldset className={styles.modes}>
          <legend className={styles.modeLabel}>表示</legend>
          {ledgerViewTabs.map((value) => (
            <button
              key={value}
              type="button"
              aria-pressed={displayedMode === value}
              onClick={() => onViewModeChange(value)}
            >
              {ledgerViewLabels[value]}
            </button>
          ))}
        </fieldset>
        <div className={styles.controls}>
          {recordMode === "purchases" && (
            <label className={`input-with-icon ${styles.search}`}>
              <Search size={16} aria-hidden="true" />
              <input
                value={searchDraft}
                onChange={(event) => changeSearch(event.target.value)}
                onCompositionStart={() => {
                  searchComposing.current = true;
                  if (searchTimer.current) clearTimeout(searchTimer.current);
                  searchTimer.current = null;
                  pendingSearch.current = null;
                }}
                onCompositionEnd={(event) => {
                  if (!searchComposing.current) return;
                  searchComposing.current = false;
                  changeSearch(event.currentTarget.value);
                }}
                onBlur={flushSearch}
                onKeyDown={(event) => {
                  if (
                    event.key === "Enter" &&
                    !searchComposing.current &&
                    !event.nativeEvent.isComposing
                  ) {
                    event.preventDefault();
                    flushSearch();
                  }
                }}
                type="search"
                name="search"
                autoComplete="off"
                placeholder="店名・品名"
                aria-label="店名・品名で検索"
              />
            </label>
          )}

          <Dialog.Root
            open={filtersOpen}
            onOpenChange={(open) => {
              if (open) setFilterEdits({});
              setFiltersOpen(open);
            }}
          >
            <Dialog.Trigger ref={disclosureButton} className={styles.disclosure} type="button">
              <SlidersHorizontal size={16} aria-hidden="true" />
              絞り込み
              {activeFilters.length > 0 && <span aria-hidden="true">{activeFilters.length}</span>}
            </Dialog.Trigger>
            <Dialog.Portal>
              <Dialog.Backdrop className="dialog-backdrop" />
              <Dialog.Popup
                className={`dialog-popup ${styles.filterDialog}`}
                initialFocus={dialogTitle}
                finalFocus={disclosureButton}
              >
                <div className={styles.filterHeader}>
                  <Dialog.Title ref={dialogTitle} tabIndex={-1}>
                    絞り込み
                  </Dialog.Title>
                  <Dialog.Close
                    className="icon-button"
                    render={<button type="button" aria-label="閉じる" />}
                  >
                    <X size={18} aria-hidden="true" />
                  </Dialog.Close>
                </div>
                <form
                  className={styles.filterForm}
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (rangeError) return;
                    if (Object.keys(filterEdits).length > 0) {
                      updateFilters(
                        draft.reviewStatusFilter && draft.reviewStatusFilter !== "PENDING"
                          ? { ...filterEdits, pendingReasonFilter: "" }
                          : filterEdits,
                      );
                    }
                    setFiltersOpen(false);
                  }}
                >
                  <div className={styles.filterScroll}>
                    <div className={styles.dateFilters}>
                      <fieldset className={styles.monthPresets}>
                        <legend>期間</legend>
                        {monthPresets.map(({ key, label }) => (
                          <button
                            key={key}
                            type="button"
                            aria-pressed={activeMonthPreset === key}
                            onClick={() => stageFilters(getLedgerMonthPresetRange(key))}
                          >
                            {label}
                          </button>
                        ))}
                      </fieldset>
                      <label className={styles.field}>
                        <span>開始</span>
                        <input
                          aria-label="開始月"
                          type="month"
                          value={draft.fromMonth}
                          onChange={(event) => stageFilters({ fromMonth: event.target.value })}
                        />
                      </label>
                      <label className={styles.field}>
                        <span>終了</span>
                        <input
                          aria-label="終了月"
                          type="month"
                          value={draft.toMonth}
                          aria-invalid={invalidMonths}
                          aria-describedby={invalidMonths ? rangeErrorId : undefined}
                          onChange={(event) => stageFilters({ toMonth: event.target.value })}
                        />
                      </label>
                    </div>

                    <div className={styles.filters}>
                      {recordMode === "purchases" ? (
                        <>
                          <label className={styles.field}>
                            <span>確認状態</span>
                            <select
                              value={
                                draft.spendingScope
                                  ? `scope:${draft.spendingScope}`
                                  : draft.reviewStatusFilter
                              }
                              onChange={(event) => {
                                const status = event.target.value;
                                if (
                                  status === "scope:CONFIRMED" ||
                                  status === "scope:INCLUDING_PENDING"
                                ) {
                                  stageFilters({
                                    spendingScope:
                                      status === "scope:CONFIRMED"
                                        ? "CONFIRMED"
                                        : "INCLUDING_PENDING",
                                    reviewStatusFilter: "",
                                    purchaseId: "",
                                  });
                                } else if (
                                  status === "" ||
                                  isOneOf(status, ["PENDING", "CONFIRMED", "REJECTED"])
                                ) {
                                  stageFilters({
                                    reviewStatusFilter: status,
                                    spendingScope: "",
                                    purchaseId: "",
                                  });
                                }
                              }}
                            >
                              <option value="">通常の一覧</option>
                              {draft.spendingScope && (
                                <>
                                  <option value="scope:CONFIRMED">確定のみ</option>
                                  <option value="scope:INCLUDING_PENDING">未確認を含む</option>
                                </>
                              )}
                              <option value="PENDING">未確認</option>
                              <option value="CONFIRMED">確定</option>
                              <option value="REJECTED">却下</option>
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>カテゴリ</span>
                            <select
                              value={draft.categoryFilter}
                              onChange={(event) =>
                                stageFilters({ categoryFilter: event.target.value })
                              }
                            >
                              <option value="">すべて</option>
                              <option value="__uncategorized">未分類</option>
                              {household.categories.map((category) => (
                                <option key={category.id} value={category.id}>
                                  {category.name}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>支払い元</span>
                            <select
                              value={draft.payerFilter}
                              onChange={(event) =>
                                stageFilters({ payerFilter: event.target.value })
                              }
                            >
                              <option value="">すべて</option>
                              {household.members.map(({ id, displayName }) => (
                                <option key={id} value={id}>
                                  {displayName}
                                </option>
                              ))}
                              <option value="SHARED">共用</option>
                              <option value="UNKNOWN">未確認</option>
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>負担した人</span>
                            <select
                              value={draft.allocationFilter}
                              onChange={(event) =>
                                stageFilters({ allocationFilter: event.target.value })
                              }
                            >
                              <option value="">すべて</option>
                              {household.members.map(({ id, displayName }) => (
                                <option key={id} value={id}>
                                  {displayName}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>情報源</span>
                            <select
                              value={draft.sourceFilter}
                              onChange={(event) =>
                                stageFilters({
                                  sourceFilter: parseLedgerSearch({
                                    sourceFilter: event.target.value,
                                  }).sourceFilter,
                                })
                              }
                            >
                              <option value="">すべて</option>
                              {Object.entries(sourceLabels).map(([key, label]) => (
                                <option key={key} value={key}>
                                  {label}
                                </option>
                              ))}
                            </select>
                          </label>
                          {(!draft.reviewStatusFilter ||
                            draft.reviewStatusFilter === "PENDING") && (
                            <label className={styles.field}>
                              <span>未確認理由</span>
                              <select
                                value={draft.pendingReasonFilter}
                                onChange={(event) =>
                                  stageFilters({
                                    pendingReasonFilter: parseLedgerSearch({
                                      pendingReasonFilter: event.target.value,
                                    }).pendingReasonFilter,
                                  })
                                }
                              >
                                <option value="">指定なし</option>
                                {Object.entries(pendingReasonLabels).map(([key, label]) => (
                                  <option key={key} value={key}>
                                    {label}
                                  </option>
                                ))}
                              </select>
                            </label>
                          )}
                          <label className={styles.field}>
                            <span>タグ</span>
                            <select
                              value={draft.tagFilter}
                              onChange={(event) => stageFilters({ tagFilter: event.target.value })}
                            >
                              <option value="">すべて</option>
                              {tags
                                .filter((tag) => !tag.archived)
                                .map((tag) => (
                                  <option key={tag.id} value={tag.id}>
                                    {tag.name}
                                  </option>
                                ))}
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>入力元</span>
                            <select
                              value={draft.originFilter}
                              onChange={(event) =>
                                stageFilters({
                                  originFilter: isOneOf(event.target.value, [
                                    "AI",
                                    "MANUAL",
                                    "UNKNOWN",
                                  ])
                                    ? event.target.value
                                    : "",
                                })
                              }
                            >
                              <option value="">すべて</option>
                              <option value="AI">AI入力</option>
                              <option value="MANUAL">手入力</option>
                              <option value="UNKNOWN">不明</option>
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>原本</span>
                            <select
                              value={draft.evidenceFilter}
                              onChange={(event) =>
                                stageFilters({
                                  evidenceFilter: isOneOf(event.target.value, ["true", "false"])
                                    ? event.target.value
                                    : "",
                                })
                              }
                            >
                              <option value="">すべて</option>
                              <option value="true">あり</option>
                              <option value="false">なし</option>
                            </select>
                          </label>
                          <fieldset className={styles.amountRange}>
                            <legend>{viewMode === "items" ? "品目額" : "購入額"}</legend>
                            <label className={styles.field}>
                              <span>下限</span>
                              <input
                                type="text"
                                inputMode="numeric"
                                pattern="[0-9]{1,12}"
                                maxLength={12}
                                placeholder="円"
                                value={draft.minimumAmount}
                                onChange={(event) =>
                                  stageFilters({ minimumAmount: event.target.value })
                                }
                              />
                            </label>
                            <label className={styles.field}>
                              <span>上限</span>
                              <input
                                type="text"
                                inputMode="numeric"
                                pattern="[0-9]{1,12}"
                                maxLength={12}
                                placeholder="円"
                                value={draft.maximumAmount}
                                aria-invalid={invalidAmounts}
                                aria-describedby={invalidAmounts ? rangeErrorId : undefined}
                                onChange={(event) =>
                                  stageFilters({ maximumAmount: event.target.value })
                                }
                              />
                            </label>
                          </fieldset>
                        </>
                      ) : (
                        <>
                          <label className={styles.field}>
                            <span>状態</span>
                            <select
                              value={draft.observationStateFilter}
                              onChange={(event) =>
                                stageFilters({
                                  observationStateFilter: isOneOf(event.target.value, [
                                    "CONFIRMED",
                                    "UNMATCHED",
                                  ])
                                    ? event.target.value
                                    : "",
                                })
                              }
                            >
                              <option value="UNMATCHED">未照合</option>
                              <option value="CONFIRMED">照合済み</option>
                              <option value="">すべて</option>
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>入力元</span>
                            <select
                              value={draft.observationSourceFilter}
                              onChange={(event) =>
                                stageFilters({
                                  observationSourceFilter: isOneOf(event.target.value, [
                                    "RECEIPT",
                                    "ORDER",
                                    "EMAIL",
                                    "CARD",
                                    "BANK",
                                  ])
                                    ? event.target.value
                                    : "",
                                })
                              }
                            >
                              <option value="">すべて</option>
                              <option value="RECEIPT">レシート</option>
                              <option value="ORDER">注文</option>
                              <option value="EMAIL">メール</option>
                              <option value="CARD">カード</option>
                              <option value="BANK">銀行</option>
                            </select>
                          </label>
                        </>
                      )}
                    </div>
                  </div>
                  <div className={styles.filterActions}>
                    {rangeError && <output id={rangeErrorId}>{rangeError}</output>}
                    <button
                      className="button button-primary"
                      type="submit"
                      disabled={Boolean(rangeError)}
                    >
                      適用
                    </button>
                  </div>
                </form>
              </Dialog.Popup>
            </Dialog.Portal>
          </Dialog.Root>
        </div>
      </div>
      {recordCount && <output className={styles.recordCount}>{recordCount}</output>}
      {activeFilters.length > 0 && (
        <fieldset className={styles.activeFilters} aria-label="適用中の条件">
          {activeFilters.map(({ label, updates }) => (
            <button
              key={label}
              className={styles.filterChip}
              type="button"
              aria-label={`${label}を解除`}
              onClick={() => {
                if ("search" in updates) resetSearchDraft();
                updateFilters(updates);
                disclosureButton.current?.focus();
              }}
            >
              {label}
              <X size={14} aria-hidden="true" />
            </button>
          ))}
          <button
            className="text-button"
            type="button"
            onClick={() => {
              resetSearchDraft();
              updateFilters({
                search: "",
                fromMonth: "",
                toMonth: "",
                categoryFilter: "",
                payerFilter: "",
                allocationFilter: "",
                sourceFilter: "",
                pendingReasonFilter: "",
                poolFilter: "",
                accountFilter: "",
                tagFilter: "",
                originFilter: "",
                reviewStatusFilter: "",
                spendingScope: "",
                evidenceFilter: "",
                minimumAmount: "",
                maximumAmount: "",
                observationSourceFilter: "",
                observationStateFilter: "UNMATCHED",
              });
              disclosureButton.current?.focus();
            }}
          >
            条件をすべて解除
          </button>
        </fieldset>
      )}
    </>
  );
}
