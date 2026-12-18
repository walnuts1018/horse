import { Search, SlidersHorizontal, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import type { Household, Tag } from "../../../shared/api";

import { isOneOf } from "../../../shared/lib";
import {
  getLedgerMonthPresetRange,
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
  "poolFilter",
  "accountFilter",
  "tagFilter",
  "originFilter",
  "reviewStatusFilter",
  "evidenceFilter",
  "observationSourceFilter",
  "observationStateFilter",
  "minimumAmount",
  "maximumAmount",
] as const satisfies ReadonlyArray<keyof LedgerSearch>;

export function LedgerFilters({
  household,
  filters,
  tags,
  recordCount,
  onFiltersChange,
  onClearSelection,
}: {
  household: Household;
  filters: LedgerSearch;
  tags: Tag[];
  recordCount: string;
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onClearSelection: () => void;
}) {
  const updateFilters = (updates: Partial<LedgerSearch>) => {
    if (selectionFilterKeys.some((key) => key in updates && filters[key] !== updates[key])) {
      onClearSelection();
    }
    onFiltersChange(updates);
  };
  const [searchInput, setSearchInput] = useState({ source: filters.search, value: filters.search });
  const searchDraft = searchInput.source === filters.search ? searchInput.value : filters.search;
  const searchTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingSearch = useRef<string | null>(null);
  const {
    recordMode,
    viewMode,
    search,
    fromMonth,
    toMonth,
    categoryFilter,
    poolFilter,
    accountFilter,
    tagFilter,
    originFilter,
    reviewStatusFilter,
    evidenceFilter,
    observationSourceFilter,
    observationStateFilter,
    minimumAmount,
    maximumAmount,
  } = filters;

  useEffect(() => {
    if (pendingSearch.current !== search) {
      pendingSearch.current = null;
      if (searchTimer.current) clearTimeout(searchTimer.current);
    }
  }, [search]);

  useEffect(
    () => () => {
      if (searchTimer.current) clearTimeout(searchTimer.current);
    },
    [],
  );

  const flushSearch = () => {
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
    const nextSearch = pendingSearch.current;
    pendingSearch.current = null;
    if (nextSearch !== null && nextSearch !== search) updateFilters({ search: nextSearch });
  };

  const resetSearchDraft = () => {
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
    pendingSearch.current = null;
    setSearchInput({ source: "", value: "" });
  };

  const changeSearch = (value: string) => {
    setSearchInput({ source: search, value });
    pendingSearch.current = value;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = setTimeout(() => {
      searchTimer.current = null;
      const nextSearch = pendingSearch.current;
      pendingSearch.current = null;
      if (nextSearch !== null) updateFilters({ search: nextSearch });
    }, 300);
  };

  const [filtersOpen, setFiltersOpen] = useState(false);
  const disclosureId = useId();
  const disclosureButton = useRef<HTMLButtonElement>(null);
  const displayedMode = recordMode === "observations" ? recordMode : viewMode;
  const displayModes = [
    { value: "purchases", label: "購入" },
    { value: "items", label: "品目" },
    { value: "observations", label: "照合" },
  ] as const;
  const monthPresets: { key: LedgerMonthPreset; label: string }[] = [
    { key: "thisMonth", label: "今月" },
    { key: "lastMonth", label: "先月" },
    { key: "lastThreeMonths", label: "過去3か月" },
  ];
  const activeMonthPreset = monthPresets.find(({ key }) => {
    const range = getLedgerMonthPresetRange(key);
    return fromMonth === range.fromMonth && toMonth === range.toMonth;
  })?.key;
  const activeFilters: { label: string; clear: () => void }[] = [];
  const addActiveFilter = (label: string, clear: () => void) =>
    activeFilters.push({ label, clear });

  if (fromMonth) addActiveFilter(`開始: ${fromMonth}`, () => updateFilters({ fromMonth: "" }));
  if (toMonth) addActiveFilter(`終了: ${toMonth}`, () => updateFilters({ toMonth: "" }));
  if (recordMode === "purchases") {
    if (search) {
      addActiveFilter(`検索: ${search}`, () => {
        resetSearchDraft();
        updateFilters({ search: "" });
      });
    }
    if (categoryFilter) {
      const categoryName =
        categoryFilter === "__uncategorized"
          ? "未分類"
          : (household.categories.find((category) => category.id === categoryFilter)?.name ??
            "カテゴリ");
      addActiveFilter(`カテゴリ: ${categoryName}`, () => updateFilters({ categoryFilter: "" }));
    }
    if (poolFilter) {
      const poolName = household.pools.find((pool) => pool.id === poolFilter)?.name ?? "負担先";
      addActiveFilter(`負担先: ${poolName}`, () => updateFilters({ poolFilter: "" }));
    }
    if (accountFilter) {
      const accountName =
        household.accounts.find((account) => account.id === accountFilter)?.name ?? "決済元";
      addActiveFilter(`決済元: ${accountName}`, () => updateFilters({ accountFilter: "" }));
    }
    if (tagFilter) {
      const tagName = tags.find((tag) => tag.id === tagFilter)?.name ?? "タグ";
      addActiveFilter(`タグ: ${tagName}`, () => updateFilters({ tagFilter: "" }));
    }
    if (originFilter) {
      const originName = { AI: "AI入力", MANUAL: "手入力", UNKNOWN: "不明" }[originFilter];
      addActiveFilter(`入力元: ${originName}`, () => updateFilters({ originFilter: "" }));
    }
    if (reviewStatusFilter) {
      const statusName = { PENDING: "未確認", CONFIRMED: "確認済み", REJECTED: "却下済み" }[
        reviewStatusFilter
      ];
      addActiveFilter(`確認: ${statusName}`, () => updateFilters({ reviewStatusFilter: "" }));
    }
    if (evidenceFilter) {
      addActiveFilter(`原本: ${evidenceFilter === "true" ? "あり" : "なし"}`, () =>
        updateFilters({ evidenceFilter: "" }),
      );
    }
    if (minimumAmount) {
      addActiveFilter(`最低額: ${minimumAmount}円`, () => updateFilters({ minimumAmount: "" }));
    }
    if (maximumAmount) {
      addActiveFilter(`最高額: ${maximumAmount}円`, () => updateFilters({ maximumAmount: "" }));
    }
  } else {
    if (observationStateFilter !== "UNMATCHED") {
      const stateName = observationStateFilter === "CONFIRMED" ? "照合済み" : "すべて";
      addActiveFilter(`状態: ${stateName}`, () =>
        updateFilters({ observationStateFilter: "UNMATCHED" }),
      );
    }
    if (observationSourceFilter) {
      const sourceName = {
        RECEIPT: "レシート",
        ORDER: "注文",
        EMAIL: "メール",
        CARD: "カード",
        BANK: "銀行",
      }[observationSourceFilter];
      addActiveFilter(`入力元: ${sourceName}`, () =>
        updateFilters({ observationSourceFilter: "" }),
      );
    }
  }

  return (
    <>
      <div className={styles.toolbar}>
        <fieldset className={styles.modes}>
          <legend className={styles.modeLabel}>表示</legend>
          {displayModes.map(({ value, label }) => (
            <button
              key={value}
              type="button"
              aria-pressed={displayedMode === value}
              onClick={() => {
                if (displayedMode === value) return;
                if (value === "observations") {
                  updateFilters({ recordMode: value });
                } else {
                  updateFilters({ recordMode: "purchases", viewMode: value });
                }
              }}
            >
              {label}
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
                onBlur={flushSearch}
                onKeyDown={(event) => {
                  if (event.key === "Enter" && !event.nativeEvent.isComposing) {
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

          <button
            ref={disclosureButton}
            className={styles.disclosure}
            type="button"
            aria-expanded={filtersOpen}
            aria-controls={disclosureId}
            onClick={() => setFiltersOpen((open) => !open)}
          >
            <SlidersHorizontal size={16} aria-hidden="true" />
            絞り込み
            {activeFilters.length > 0 && <span aria-hidden="true">{activeFilters.length}</span>}
          </button>
        </div>
      </div>
      <div id={disclosureId} hidden={!filtersOpen} className={styles.filterPanel}>
        <div className={styles.dateFilters}>
          <fieldset className={styles.monthPresets}>
            <legend>期間</legend>
            {monthPresets.map(({ key, label }) => (
              <button
                key={key}
                type="button"
                aria-pressed={activeMonthPreset === key}
                onClick={() => updateFilters(getLedgerMonthPresetRange(key))}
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
              value={fromMonth}
              onChange={(event) => updateFilters({ fromMonth: event.target.value })}
            />
          </label>
          <label className={styles.field}>
            <span>終了</span>
            <input
              aria-label="終了月"
              type="month"
              value={toMonth}
              onChange={(event) => updateFilters({ toMonth: event.target.value })}
            />
          </label>
        </div>

        <div className={styles.filters}>
          {recordMode === "purchases" ? (
            <>
              <label className={styles.field}>
                <span>確認状態</span>
                <select
                  value={reviewStatusFilter}
                  onChange={(event) => {
                    const status = event.target.value;
                    if (status === "" || isOneOf(status, ["PENDING", "CONFIRMED", "REJECTED"])) {
                      updateFilters({ reviewStatusFilter: status, purchaseId: "" });
                    }
                  }}
                >
                  <option value="">通常の一覧</option>
                  <option value="PENDING">未確認</option>
                  <option value="CONFIRMED">確認済み</option>
                  <option value="REJECTED">却下済み</option>
                </select>
              </label>
              <label className={styles.field}>
                <span>カテゴリ</span>
                <select
                  value={categoryFilter}
                  onChange={(event) => updateFilters({ categoryFilter: event.target.value })}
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
                <span>負担先</span>
                <select
                  value={poolFilter}
                  onChange={(event) => updateFilters({ poolFilter: event.target.value })}
                >
                  <option value="">すべて</option>
                  {household.pools.map((pool) => (
                    <option key={pool.id} value={pool.id}>
                      {pool.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className={styles.field}>
                <span>決済元</span>
                <select
                  value={accountFilter}
                  onChange={(event) => updateFilters({ accountFilter: event.target.value })}
                >
                  <option value="">すべて</option>
                  {household.accounts.map((account) => (
                    <option key={account.id} value={account.id}>
                      {account.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className={styles.field}>
                <span>タグ</span>
                <select
                  value={tagFilter}
                  onChange={(event) => updateFilters({ tagFilter: event.target.value })}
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
                  value={originFilter}
                  onChange={(event) =>
                    updateFilters({
                      originFilter: isOneOf(event.target.value, ["AI", "MANUAL", "UNKNOWN"])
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
                  value={evidenceFilter}
                  onChange={(event) =>
                    updateFilters({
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
                    type="number"
                    min="0"
                    inputMode="numeric"
                    placeholder="円"
                    value={minimumAmount}
                    onChange={(event) => updateFilters({ minimumAmount: event.target.value })}
                  />
                </label>
                <label className={styles.field}>
                  <span>上限</span>
                  <input
                    type="number"
                    min="0"
                    inputMode="numeric"
                    placeholder="円"
                    value={maximumAmount}
                    onChange={(event) => updateFilters({ maximumAmount: event.target.value })}
                  />
                </label>
              </fieldset>
            </>
          ) : (
            <>
              <label className={styles.field}>
                <span>状態</span>
                <select
                  value={observationStateFilter}
                  onChange={(event) =>
                    updateFilters({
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
                  value={observationSourceFilter}
                  onChange={(event) =>
                    updateFilters({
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
        <div className={styles.filterActions}>
          <button
            className={styles.disclosure}
            type="button"
            onClick={() => {
              setFiltersOpen(false);
              disclosureButton.current?.focus();
            }}
          >
            閉じる
          </button>
        </div>
      </div>
      {recordCount && (
        <p className={styles.recordCount} role="status">
          {recordCount}
        </p>
      )}
      {activeFilters.length > 0 && (
        <div className={styles.activeFilters} role="group" aria-label="適用中の条件">
          {activeFilters.map(({ label, clear }) => (
            <button
              key={label}
              className={styles.filterChip}
              type="button"
              aria-label={`${label}を解除`}
              onClick={() => {
                clear();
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
                poolFilter: "",
                accountFilter: "",
                tagFilter: "",
                originFilter: "",
                reviewStatusFilter: "",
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
        </div>
      )}
    </>
  );
}
