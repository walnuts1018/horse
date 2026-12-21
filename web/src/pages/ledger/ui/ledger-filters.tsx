import type { RefObject } from "react";

import { Dialog } from "@base-ui/react/dialog";
import { SlidersHorizontal, X } from "lucide-react";
import { useCallback, useId, useLayoutEffect, useRef, useState } from "react";

import type { CategoryColors, Household, Tag } from "../../../shared/api";

import { categoryOptions } from "../../../entities/household";
import { formatYen, isOneOf } from "../../../shared/lib";
import { CategoryColorLabel } from "../../../shared/ui";
import {
  defaultLedgerFilters,
  getLedgerMonthPresetRange,
  parseLedgerAmount,
  parseLedgerSearch,
  pendingReasonLabels,
  sourceLabels,
  type LedgerMonthPreset,
  type LedgerSearch,
} from "../model/ledger-search";
import { LedgerSearchInput } from "./ledger-search-input";

import styles from "./ledger-search.module.css";

export const ledgerViewTabs = ["purchases", "items"] as const;
const originLabels = { AI: "AI入力", MANUAL: "手入力", UNKNOWN: "不明" } as const;
const evidenceLabels = { true: "あり", false: "なし" } as const;
const ledgerViewLabels = {
  purchases: "会計",
  items: "品目",
} satisfies Record<LedgerSearch["viewMode"], string>;

const advancedCount = (value: LedgerSearch) =>
  [
    value.sourceFilter,
    value.originFilter,
    value.pendingReasonFilter,
    value.evidenceFilter,
    value.tagFilter,
    value.poolFilter,
    value.accountFilter,
  ].filter(Boolean).length;

const displayMonth = (value: string) => {
  const [year, month] = value.split("-");
  return `${year}年${Number(month)}月`;
};

export function LedgerFilters({
  household,
  categoryColors,
  filters,
  tags,
  onFiltersChange,
  onClearFilters,
  onViewModeChange,
  disclosureButton,
}: {
  household: Household;
  categoryColors?: CategoryColors;
  filters: LedgerSearch;
  tags: Tag[];
  onFiltersChange: (updates: Partial<LedgerSearch>) => void;
  onClearFilters: () => void;
  onViewModeChange: (mode: LedgerSearch["viewMode"]) => void;
  disclosureButton: RefObject<HTMLButtonElement | null>;
}) {
  const categories = categoryOptions(household.categories);
  const submitSearch = useCallback(
    (search: string) => onFiltersChange({ search }),
    [onFiltersChange],
  );
  const {
    recordMode,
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
    observationSourceFilter,
    observationStateFilter,
    minimumAmount,
    maximumAmount,
    amountBasis,
  } = filters;

  const chipGroup = useRef<HTMLFieldSetElement>(null);
  const removedFocus = useRef<{
    removed: string;
    nearby: string[];
  }>(null);
  useLayoutEffect(() => {
    const pending = removedFocus.current;
    if (!pending) return;
    const choices = [
      ...(chipGroup.current?.querySelectorAll<HTMLButtonElement>("[data-filter-chip]") ?? []),
    ];
    if (choices.some((choice) => choice.dataset.filterChip === pending.removed)) return;
    const frame = window.requestAnimationFrame(() => {
      if (removedFocus.current !== pending) return;
      removedFocus.current = null;
      if (document.activeElement instanceof HTMLInputElement) return;
      const next = pending.nearby
        .map((label) =>
          choices.find((choice) => choice.isConnected && choice.dataset.filterChip === label),
        )
        .find(Boolean);
      (next ?? disclosureButton.current)?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(frame);
  });

  const [filtersOpen, setFiltersOpen] = useState(false);
  const [customPeriodOpen, setCustomPeriodOpen] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [filterEdits, setFilterEdits] = useState<Partial<LedgerSearch>>({});
  const rangeErrorId = useId();
  const filterCountId = useId();
  const dialogTitle = useRef<HTMLHeadingElement>(null);
  const draft = { ...filters, ...filterEdits };
  const draftValues: Record<string, string | undefined> = draft;
  const hasDraftFilters = Object.entries(defaultLedgerFilters).some(([key, baseline]) => {
    if (key === "search") return false;
    return key === "amountBasis" || key === "merchantFilter"
      ? draftValues[key] !== baseline
      : (draftValues[key] ?? "") !== baseline;
  });
  const selectableTags = tags.filter(({ id, archived }) => !archived || id === draft.tagFilter);
  const stageFilters = (updates: Partial<LedgerSearch>) =>
    setFilterEdits((current) => ({ ...current, ...updates }));
  const invalidMonths = Boolean(
    draft.fromMonth && draft.toMonth && draft.fromMonth > draft.toMonth,
  );
  const minYen = parseLedgerAmount(draft.minimumAmount);
  const maxYen = parseLedgerAmount(draft.maximumAmount);
  const invalidMin = recordMode === "purchases" && Boolean(draft.minimumAmount && !minYen);
  const invalidMax = recordMode === "purchases" && Boolean(draft.maximumAmount && !maxYen);
  const invalidAmounts =
    recordMode === "purchases" && Boolean(minYen && maxYen && Number(minYen) > Number(maxYen));
  const rangeError = invalidMonths
    ? "終了月は開始月以降にしてください"
    : invalidMin || invalidMax
      ? "金額は0以上の整数で12桁まで入力してください"
      : invalidAmounts
        ? "上限は下限以上にしてください"
        : "";
  const displayedMode = recordMode === "observations" ? recordMode : viewMode;
  const monthPresets: { key: LedgerMonthPreset; label: string }[] = [
    { key: "thisMonth", label: "今月" },
    { key: "lastMonth", label: "先月" },
    { key: "lastThreeMonths", label: "過去3か月" },
  ];
  const monthPresetOf = (from: string, to: string) =>
    monthPresets.find(({ key }) => {
      const range = getLedgerMonthPresetRange(key);
      return from === range.fromMonth && to === range.toMonth;
    })?.key;
  const activeMonthPreset = monthPresetOf(draft.fromMonth, draft.toMonth);
  const hasCustomPeriod = Boolean((fromMonth || toMonth) && !monthPresetOf(fromMonth, toMonth));
  const showPendingReasons =
    draft.spendingScope !== "CONFIRMED" &&
    (!draft.reviewStatusFilter || draft.reviewStatusFilter === "PENDING");
  const draftAdvancedCount = advancedCount(draft);
  const activeFilters: { label: string; updates: Partial<LedgerSearch>; categoryId?: string }[] =
    [];
  const addActiveFilter = (label: string, updates: Partial<LedgerSearch>, categoryId?: string) =>
    activeFilters.push({ label, updates, categoryId });

  if (fromMonth || toMonth) {
    const start = fromMonth ? displayMonth(fromMonth) : "";
    const end = toMonth ? displayMonth(toMonth) : "";
    const period =
      fromMonth === toMonth
        ? start
        : start && end
          ? `${start}〜${end}`
          : start
            ? `${start}以降`
            : `${end}まで`;
    addActiveFilter(`期間: ${period}`, {
      fromMonth: "",
      toMonth: "",
    });
  }
  if (recordMode === "purchases") {
    if (merchantFilter !== undefined) {
      addActiveFilter(`店舗: ${merchantFilter || "店舗未入力"}`, { merchantFilter: undefined });
    }
    if (categoryFilter) {
      const categoryName =
        categoryFilter === "__uncategorized"
          ? "未分類"
          : (categories.find((category) => category.id === categoryFilter)?.label ?? "カテゴリ");
      addActiveFilter(
        `カテゴリ: ${categoryName}`,
        { categoryFilter: "" },
        categoryFilter === "__uncategorized" ? undefined : categoryFilter,
      );
    }
    const memberName = (id: string) =>
      household.members.find((member) => member.id === id)?.displayName;
    if (payerFilter) {
      const names: Record<string, string> = { SHARED: "共用口座", UNKNOWN: "未確認" };
      addActiveFilter(
        `登録時の支払い元: ${names[payerFilter] ?? memberName(payerFilter) ?? "メンバー"}`,
        {
          payerFilter: "",
        },
      );
    }
    if (allocationFilter) {
      addActiveFilter(`登録時の負担者: ${memberName(allocationFilter) ?? "メンバー"}`, {
        allocationFilter: "",
      });
    }
    if (sourceFilter) {
      addActiveFilter(`資料の種類: ${sourceLabels[sourceFilter]}`, { sourceFilter: "" });
    }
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
      addActiveFilter(`入力方法: ${originLabels[originFilter]}`, { originFilter: "" });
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
      addActiveFilter(`資料: ${evidenceLabels[evidenceFilter]}`, {
        evidenceFilter: "",
      });
    }
    if (minimumAmount || maximumAmount) {
      const amountLabel =
        viewMode === "items" ? "品目額" : amountBasis === "effective" ? "調整後の会計額" : "会計額";
      const minimum = minimumAmount ? formatYen(Number(minimumAmount)) : "";
      const maximum = maximumAmount ? formatYen(Number(maximumAmount)) : "";
      const range =
        minimum && maximum
          ? `${minimum}〜${maximum}`
          : minimum
            ? `${minimum}以上`
            : `${maximum}以下`;
      addActiveFilter(`${amountLabel}: ${range}`, {
        minimumAmount: "",
        maximumAmount: "",
      });
    }
  } else {
    if (observationStateFilter !== "UNMATCHED") {
      const stateName = observationStateFilter === "CONFIRMED" ? "照合済み" : "すべて";
      addActiveFilter(`状態: ${stateName}`, { observationStateFilter: "UNMATCHED" });
    }
    if (observationSourceFilter) {
      addActiveFilter(`資料の種類: ${sourceLabels[observationSourceFilter]}`, {
        observationSourceFilter: "",
      });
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
            <LedgerSearchInput search={search} onSearchChange={submitSearch} />
          )}

          <Dialog.Root
            open={filtersOpen}
            onOpenChange={(open) => {
              if (open) {
                setFilterEdits({});
                setCustomPeriodOpen(hasCustomPeriod);
                setAdvancedOpen(advancedCount(filters) > 0);
              }
              setFiltersOpen(open);
            }}
          >
            <span id={filterCountId} className={styles.modeLabel}>
              {activeFilters.length > 0 ? `${activeFilters.length}件の絞り込みを適用中` : ""}
            </span>
            <Dialog.Trigger
              ref={disclosureButton}
              className={styles.disclosure}
              type="button"
              aria-describedby={activeFilters.length > 0 ? filterCountId : undefined}
            >
              <SlidersHorizontal size={16} aria-hidden="true" />
              絞り込み
              <span aria-hidden="true" data-empty={activeFilters.length === 0 || undefined}>
                {activeFilters.length}
              </span>
            </Dialog.Trigger>
            <Dialog.Portal>
              <Dialog.Backdrop className="dialog-backdrop" />
              <Dialog.Popup
                className={`dialog-popup ${styles.filterDialog}`}
                initialFocus={dialogTitle}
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
                      onFiltersChange({
                        ...filterEdits,
                        ...("minimumAmount" in filterEdits ? { minimumAmount: minYen } : {}),
                        ...("maximumAmount" in filterEdits ? { maximumAmount: maxYen } : {}),
                        ...(!showPendingReasons && recordMode === "purchases"
                          ? { pendingReasonFilter: "" }
                          : {}),
                      });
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
                            onClick={() => {
                              stageFilters(
                                activeMonthPreset === key
                                  ? { fromMonth: "", toMonth: "" }
                                  : getLedgerMonthPresetRange(key),
                              );
                              setCustomPeriodOpen(false);
                            }}
                          >
                            {label}
                          </button>
                        ))}
                      </fieldset>
                      <details
                        className={styles.filterDetails}
                        open={customPeriodOpen}
                        onToggle={(event) => setCustomPeriodOpen(event.currentTarget.open)}
                      >
                        <summary>開始月と終了月を指定</summary>
                        <div className={styles.monthFields}>
                          <label className={styles.field}>
                            <span>開始月</span>
                            <input
                              type="month"
                              value={draft.fromMonth}
                              onChange={(event) => stageFilters({ fromMonth: event.target.value })}
                            />
                          </label>
                          <label className={styles.field}>
                            <span>終了月</span>
                            <input
                              type="month"
                              value={draft.toMonth}
                              aria-invalid={invalidMonths}
                              aria-describedby={invalidMonths ? rangeErrorId : undefined}
                              onChange={(event) => stageFilters({ toMonth: event.target.value })}
                            />
                          </label>
                        </div>
                      </details>
                    </div>

                    <div className={styles.filters}>
                      {recordMode === "purchases" ? (
                        <>
                          {draft.merchantFilter !== undefined && (
                            <button
                              className={styles.filterChip}
                              type="button"
                              aria-label={`店舗: ${draft.merchantFilter || "店舗未入力"}を解除`}
                              onClick={() => stageFilters({ merchantFilter: undefined })}
                            >
                              店舗: {draft.merchantFilter || "店舗未入力"}
                              <X size={14} aria-hidden="true" />
                            </button>
                          )}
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
                                    ...(status === "scope:CONFIRMED"
                                      ? { pendingReasonFilter: "" }
                                      : {}),
                                    purchaseId: "",
                                  });
                                } else if (
                                  status === "" ||
                                  isOneOf(status, ["PENDING", "CONFIRMED", "REJECTED"])
                                ) {
                                  stageFilters({
                                    reviewStatusFilter: status,
                                    spendingScope: "",
                                    ...(status && status !== "PENDING"
                                      ? { pendingReasonFilter: "" }
                                      : {}),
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
                              {categories.map((category) => (
                                <option key={category.id} value={category.id}>
                                  {category.label}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>登録時の支払い元</span>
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
                              <option value="SHARED">共用口座</option>
                              <option value="UNKNOWN">未確認</option>
                            </select>
                          </label>
                          <label className={styles.field}>
                            <span>登録時の負担者</span>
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
                          <fieldset className={styles.amountRange}>
                            <legend>{viewMode === "items" ? "品目額" : "会計額"}</legend>
                            {viewMode === "purchases" && (
                              <label className={`${styles.field} ${styles.amountBasis}`}>
                                <span className={styles.modeLabel}>会計額の基準</span>
                                <select
                                  value={draft.amountBasis ?? ""}
                                  onChange={(event) =>
                                    stageFilters({
                                      amountBasis:
                                        event.currentTarget.value === "effective"
                                          ? "effective"
                                          : undefined,
                                    })
                                  }
                                >
                                  <option value="">品目の合計</option>
                                  <option value="effective">調整後の会計額</option>
                                </select>
                              </label>
                            )}
                            <label className={styles.field}>
                              <span>下限</span>
                              <input
                                type="text"
                                inputMode="numeric"
                                placeholder="円"
                                value={draft.minimumAmount}
                                aria-invalid={invalidMin}
                                aria-describedby={
                                  invalidMin && !invalidMonths ? rangeErrorId : undefined
                                }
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
                                placeholder="円"
                                value={draft.maximumAmount}
                                aria-invalid={invalidMax || invalidAmounts}
                                aria-describedby={
                                  (invalidMax || invalidAmounts) && !invalidMonths
                                    ? rangeErrorId
                                    : undefined
                                }
                                onChange={(event) =>
                                  stageFilters({ maximumAmount: event.target.value })
                                }
                              />
                            </label>
                          </fieldset>
                          <details
                            className={styles.filterDetails}
                            open={advancedOpen}
                            onToggle={(event) => setAdvancedOpen(event.currentTarget.open)}
                          >
                            <summary>
                              その他の条件{draftAdvancedCount > 0 && ` (${draftAdvancedCount})`}
                            </summary>
                            <div className={styles.filters}>
                              <label className={styles.field}>
                                <span>資料の種類</span>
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
                              {showPendingReasons && (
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
                              {(selectableTags.length > 0 || draft.tagFilter) && (
                                <label className={styles.field}>
                                  <span>タグ</span>
                                  <select
                                    value={draft.tagFilter}
                                    onChange={(event) =>
                                      stageFilters({ tagFilter: event.target.value })
                                    }
                                  >
                                    <option value="">すべて</option>
                                    {selectableTags.map((tag) => (
                                      <option key={tag.id} value={tag.id}>
                                        {tag.name}
                                      </option>
                                    ))}
                                  </select>
                                </label>
                              )}
                              {draft.poolFilter && (
                                <button
                                  className={styles.filterChip}
                                  type="button"
                                  onClick={() => stageFilters({ poolFilter: "" })}
                                >
                                  負担先:{" "}
                                  {household.pools.find(({ id }) => id === draft.poolFilter)?.name}
                                  <X aria-hidden="true" size={14} />
                                </button>
                              )}
                              {draft.accountFilter && (
                                <button
                                  className={styles.filterChip}
                                  type="button"
                                  onClick={() => stageFilters({ accountFilter: "" })}
                                >
                                  決済元:{" "}
                                  {
                                    household.accounts.find(({ id }) => id === draft.accountFilter)
                                      ?.name
                                  }
                                  <X aria-hidden="true" size={14} />
                                </button>
                              )}
                              <label className={styles.field}>
                                <span>入力方法</span>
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
                                <span>資料の有無</span>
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
                            </div>
                          </details>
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
                            <span>資料の種類</span>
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
                              {Object.entries(sourceLabels).map(([kind, label]) => (
                                <option key={kind} value={kind}>
                                  {label}
                                </option>
                              ))}
                            </select>
                          </label>
                        </>
                      )}
                    </div>
                  </div>
                  <div className={styles.filterActions}>
                    {rangeError && <output id={rangeErrorId}>{rangeError}</output>}
                    <div className={styles.filterButtons}>
                      <button
                        className="text-button"
                        type="button"
                        data-empty={!hasDraftFilters || undefined}
                        onClick={() => {
                          setFilterEdits({ ...defaultLedgerFilters, search: filters.search });
                          setCustomPeriodOpen(false);
                          setAdvancedOpen(false);
                        }}
                      >
                        条件をリセット
                      </button>
                      <button
                        className="button button-primary"
                        type="submit"
                        disabled={Boolean(rangeError)}
                      >
                        適用
                      </button>
                    </div>
                  </div>
                </form>
              </Dialog.Popup>
            </Dialog.Portal>
          </Dialog.Root>
        </div>
      </div>
      {activeFilters.length > 0 && (
        <fieldset ref={chipGroup} className={styles.activeFilters} aria-label="適用中の条件">
          {activeFilters.map(({ label, updates, categoryId }) => (
            <button
              key={label}
              className={styles.filterChip}
              type="button"
              aria-label={`${label}を解除`}
              data-filter-chip={label}
              onClick={() => {
                const index = activeFilters.findIndex((entry) => entry.label === label);
                removedFocus.current = {
                  removed: label,
                  nearby: [
                    ...activeFilters.slice(index + 1),
                    ...activeFilters.slice(0, index).toReversed(),
                  ].map((entry) => entry.label),
                };
                onFiltersChange(updates);
              }}
            >
              <CategoryColorLabel label={label} categoryId={categoryId} colors={categoryColors} />
              <X size={14} aria-hidden="true" />
            </button>
          ))}
          {activeFilters.length > 1 && (
            <button className="text-button" type="button" onClick={onClearFilters}>
              条件をすべて解除
            </button>
          )}
        </fieldset>
      )}
    </>
  );
}
