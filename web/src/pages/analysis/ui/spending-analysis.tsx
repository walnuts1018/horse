import { Dialog } from "@base-ui/react/dialog";
import { Link } from "@tanstack/react-router";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { useId, type CSSProperties, type ReactNode } from "react";

import type { Household } from "../../../shared/api";

import { categoryOptions } from "../../../entities/household";
import { formatYen } from "../../../shared/lib";
import {
  expenseShare,
  monthLabel,
  shiftSpendingMonth,
  spendingLedgerSearch,
  spendingMonths,
  spendingSeries,
  type SpendingRow,
} from "../model/spending-analysis";

import "./spending-analysis.css";

type SpendingStyle = CSSProperties & {
  "--spending-color"?: string;
  "--spending-positive"?: string;
  "--spending-negative"?: string;
};

type SeriesMonth = ReturnType<typeof spendingSeries>[number];
type Category = SeriesMonth["categories"][number];

type AnalysisSelection = {
  month: string;
  includePending: boolean;
};

type Controls = AnalysisSelection & {
  onSelection: (next: AnalysisSelection) => void;
};

export function SpendingAnalysis({
  month,
  includePending,
  onSelection,
  headerAction,
  children,
}: Controls & { headerAction?: ReactNode; children: ReactNode }) {
  const previous = shiftSpendingMonth(month, -1);
  const following = shiftSpendingMonth(month, 1);
  const changeMonth = (next: string) => onSelection({ month: next, includePending });

  return (
    <div className="spending-analysis">
      <header className="spending-heading">
        <div className="spending-heading-title">
          <h1>分析</h1>
          {headerAction}
        </div>
        <div className="spending-controls">
          <div className="spending-month" aria-label="表示する月">
            <button
              className="icon-button"
              type="button"
              aria-label="前月"
              disabled={!previous}
              onClick={() => {
                if (previous) changeMonth(previous);
              }}
            >
              <ChevronLeft size={20} aria-hidden="true" />
            </button>
            <strong aria-live="polite">{monthLabel(month)}</strong>
            <button
              className="icon-button"
              type="button"
              aria-label="翌月"
              disabled={!following}
              onClick={() => {
                if (following) changeMonth(following);
              }}
            >
              <ChevronRight size={20} aria-hidden="true" />
            </button>
          </div>
          <fieldset className="spending-scope" aria-label="確認状態">
            <button
              type="button"
              aria-pressed={!includePending}
              onClick={() => {
                if (includePending) onSelection({ month, includePending: false });
              }}
            >
              確定のみ
            </button>
            <button
              type="button"
              aria-pressed={includePending}
              onClick={() => {
                if (!includePending) onSelection({ month, includePending: true });
              }}
            >
              未確認を含む
            </button>
          </fieldset>
        </div>
      </header>
      {children}
    </div>
  );
}

export function SpendingCharts({
  householdId,
  month,
  includePending,
  onSelection,
  rows,
  months,
  pendingWithoutItemsCount = 0,
  colors,
  categories,
}: Controls & {
  householdId: string;
  rows: readonly SpendingRow[];
  months?: readonly string[];
  pendingWithoutItemsCount?: number;
  colors?: Readonly<Record<string, number>>;
  categories?: Household["categories"];
}) {
  const labels = new Map(categoryOptions(categories ?? []).map(({ id, label }) => [id, label]));
  const labeledRows = rows.map((row) => ({
    ...row,
    categoryName: row.categoryId
      ? (labels.get(row.categoryId) ?? row.categoryName)
      : row.categoryName,
  }));
  const series = spendingSeries(months ?? spendingMonths(month), labeledRows, colors);
  const selected = series.find((row) => row.month === month);
  const titleId = useId();
  if (!selected) return null;
  return (
    <div className="spending-cards">
      <section className="spending-card" aria-labelledby={titleId}>
        <div className="spending-card-heading">
          <h2 id={titleId}>カテゴリ別</h2>
          <div className="spending-totals">
            <span className="spending-refund" aria-hidden={selected.refundYen <= 0}>
              {selected.refundYen > 0
                ? `返金・マイナス ${formatYen(-selected.refundYen)}`
                : "\u00a0"}
            </span>
            <b>差引 {formatYen(selected.amountYen)}</b>
          </div>
        </div>
        {includePending && (
          <p className="spending-empty spending-coverage" aria-hidden={!pendingWithoutItemsCount}>
            {pendingWithoutItemsCount > 0
              ? `品目なしの未確認 ${pendingWithoutItemsCount}件`
              : "\u00a0"}
          </p>
        )}
        <div className="spending-month-breakdown">
          <Donut householdId={householdId} data={selected} includePending={includePending} />
          <div className="spending-legend-preview">
            {selected.categories.length > 0 ? (
              <CategoryLinks
                householdId={householdId}
                data={selected}
                includePending={includePending}
                summary
              />
            ) : (
              <p className="spending-empty spending-legend-empty">この月の支出はありません</p>
            )}
            <Dialog.Root>
              <Dialog.Trigger className="text-button spending-category-trigger">
                すべてのカテゴリ
                <ChevronRight size={16} aria-hidden="true" />
              </Dialog.Trigger>
              <CategoryPopup
                householdId={householdId}
                includePending={includePending}
                data={selected}
              />
            </Dialog.Root>
          </div>
        </div>
      </section>
      <MonthlyTrend
        householdId={householdId}
        includePending={includePending}
        series={series}
        selected={selected}
        onMonth={(next) => onSelection({ month: next, includePending })}
      />
    </div>
  );
}

function CategoryLinks({
  householdId,
  data,
  includePending,
  summary = false,
}: {
  householdId: string;
  data: SeriesMonth;
  includePending: boolean;
  summary?: boolean;
}) {
  const categories = data.categories.toSorted(
    (a, b) => b.expenseYen + b.refundYen - (a.expenseYen + a.refundYen),
  );
  return (
    <ul className={summary ? "spending-legend spending-legend-summary" : "spending-legend"}>
      {(summary ? categories.slice(0, 4) : categories).map((row) => (
        <li key={row.key}>
          <Link
            className="spending-category"
            to="/households/$householdId/ledger"
            params={{ householdId }}
            search={spendingLedgerSearch(data.month, row.categoryId, includePending)}
          >
            <span className="spending-swatch" style={categoryColor(row)} aria-hidden="true" />
            <span className="spending-category-name">{row.categoryName ?? "未分類"}</span>
            <span className="spending-category-values">
              {row.expenseYen === 0 && row.refundYen > 0 ? (
                <>
                  <strong>{formatYen(-row.refundYen)}</strong>
                  <span>マイナス</span>
                </>
              ) : (
                <>
                  <strong>{formatYen(row.expenseYen)}</strong>
                  <span>{expenseShare(row.expenseYen, data.expenseYen)}</span>
                  {!summary && row.refundYen > 0 && (
                    <small>マイナス {formatYen(-row.refundYen)}</small>
                  )}
                </>
              )}
            </span>
            <ChevronRight size={16} aria-hidden="true" />
          </Link>
        </li>
      ))}
    </ul>
  );
}

function CategoryPopup({
  householdId,
  includePending,
  data,
  onShowMonth,
}: {
  householdId: string;
  includePending: boolean;
  data: SeriesMonth;
  onShowMonth?: () => void;
}) {
  return (
    <Dialog.Portal>
      <Dialog.Backdrop className="dialog-backdrop" />
      <Dialog.Popup className="dialog-popup spending-category-dialog">
        <div className="dialog-header">
          <Dialog.Title>{monthLabel(data.month)}のカテゴリ</Dialog.Title>
          <Dialog.Close className="icon-button" aria-label="閉じる">
            <X size={20} aria-hidden="true" />
          </Dialog.Close>
        </div>
        {data.categories.length === 0 ? (
          <p className="spending-empty">この月の支出はありません</p>
        ) : (
          <CategoryLinks householdId={householdId} data={data} includePending={includePending} />
        )}
        {onShowMonth && (
          <Dialog.Close className="text-button spending-category-trigger" onClick={onShowMonth}>
            この月の分析
            <ChevronRight size={16} aria-hidden="true" />
          </Dialog.Close>
        )}
      </Dialog.Popup>
    </Dialog.Portal>
  );
}

function categoryColor(category: Category): SpendingStyle {
  return { "--spending-color": `var(--chart-${category.color})` };
}

function donutSegments(data: SeriesMonth) {
  let offset = 0;
  return data.categories
    .filter(({ expenseYen }) => expenseYen > 0)
    .map((row) => {
      const portion = (100 * row.expenseYen) / data.expenseYen;
      const segment = { row, portion, offset };
      offset += portion;
      return segment;
    });
}

function Donut({
  householdId,
  data,
  includePending,
}: {
  householdId: string;
  data: SeriesMonth;
  includePending: boolean;
}) {
  return (
    <div className="spending-donut">
      <svg viewBox="0 0 100 100" aria-hidden="true" focusable="false">
        <circle className="spending-donut-track" cx="50" cy="50" r="39" />
        {donutSegments(data).map(({ row, portion, offset }) => (
          <Link
            key={row.key}
            to="/households/$householdId/ledger"
            params={{ householdId }}
            search={spendingLedgerSearch(data.month, row.categoryId, includePending)}
            tabIndex={-1}
          >
            <circle
              className="spending-donut-segment"
              cx="50"
              cy="50"
              r="39"
              style={categoryColor(row)}
              pathLength={100}
              strokeDasharray={`${portion} 100`}
              strokeDashoffset={-offset}
              transform="rotate(-90 50 50)"
            />
          </Link>
        ))}
      </svg>
      <div className="spending-donut-total">
        <span>支出</span>
        <strong>{formatYen(data.expenseYen)}</strong>
      </div>
    </div>
  );
}

function MonthlyTrend({
  householdId,
  includePending,
  series,
  selected,
  onMonth,
}: {
  householdId: string;
  includePending: boolean;
  series: readonly SeriesMonth[];
  selected: SeriesMonth;
  onMonth: (month: string) => void;
}) {
  const label = useId();
  const month = selected.month;
  const maxExpense = Math.max(0, ...series.map((row) => row.expenseYen));
  const maxRefund = Math.max(0, ...series.map((row) => row.refundYen));
  const positive = maxExpense || maxRefund ? (100 * maxExpense) / (maxExpense + maxRefund) : 100;
  const ratios: SpendingStyle = {
    "--spending-positive": `${positive}fr`,
    "--spending-negative": `${100 - positive}fr`,
  };
  return (
    <section className="spending-card spending-trend" aria-labelledby={label}>
      <div className="spending-card-heading">
        <h2 id={label}>月別の推移</h2>
        <div className="spending-totals">
          <span>支出 ↑</span>
          <span>返金・マイナス ↓</span>
        </div>
      </div>
      <Dialog.Root<string>>
        {({ payload }) => {
          const active = series.find((entry) => entry.month === payload) ?? selected;
          return (
            <>
              <ol className="spending-trend-list" style={ratios}>
                {series.map((entry) => (
                  <li key={entry.month}>
                    <div className="spending-trajectories">
                      <MonthlyStack
                        householdId={householdId}
                        includePending={includePending}
                        entry={entry}
                        magnitude="expenseYen"
                        maximum={maxExpense}
                      />
                      <span className="spending-baseline" />
                      <MonthlyStack
                        householdId={householdId}
                        includePending={includePending}
                        entry={entry}
                        magnitude="refundYen"
                        maximum={maxRefund}
                      />
                    </div>
                    <Dialog.Trigger
                      className="spending-trend-trigger"
                      payload={entry.month}
                      aria-current={entry.month === month ? "date" : undefined}
                      aria-label={`${monthLabel(entry.month)}のカテゴリ 支出${formatYen(entry.expenseYen)} 返金・マイナス${formatYen(entry.refundYen === 0 ? 0 : -entry.refundYen)}`}
                    >
                      {Number(entry.month.slice(5))}月
                    </Dialog.Trigger>
                  </li>
                ))}
              </ol>
              <CategoryPopup
                householdId={householdId}
                includePending={includePending}
                data={active}
                onShowMonth={active.month === month ? undefined : () => onMonth(active.month)}
              />
            </>
          );
        }}
      </Dialog.Root>
    </section>
  );
}

function MonthlyStack({
  householdId,
  includePending,
  entry,
  magnitude,
  maximum,
}: {
  householdId: string;
  includePending: boolean;
  entry: SeriesMonth;
  magnitude: "expenseYen" | "refundYen";
  maximum: number;
}) {
  const positive = magnitude === "expenseYen";
  return (
    <span
      className={
        positive
          ? "spending-stack spending-stack-positive"
          : "spending-stack spending-stack-negative"
      }
    >
      {entry.categories
        .filter((row) => row[magnitude] > 0)
        .map((row) => {
          const label = `${row.categoryName ?? "未分類"} ${formatYen(row[magnitude] * (positive ? 1 : -1))}`;
          return (
            <span
              className="spending-stack-segment"
              key={row.key}
              style={{ ...categoryColor(row), blockSize: `${(100 * row[magnitude]) / maximum}%` }}
            >
              <Link
                className="spending-stack-link"
                to="/households/$householdId/ledger"
                params={{ householdId }}
                search={spendingLedgerSearch(entry.month, row.categoryId, includePending)}
                tabIndex={-1}
                aria-label={`${monthLabel(entry.month)} ${label}`}
                title={label}
              />
            </span>
          );
        })}
    </span>
  );
}
