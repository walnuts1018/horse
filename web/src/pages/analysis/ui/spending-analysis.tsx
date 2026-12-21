import { Dialog } from "@base-ui/react/dialog";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronLeft, ChevronRight, X } from "lucide-react";
import { useId, useState, type CSSProperties, type ReactNode, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { categoryOptions } from "../../../entities/household";
import { formatYen, japanMonth } from "../../../shared/lib";
import {
  expenseShare,
  monthLabel,
  shiftSpendingMonth,
  spendingLedgerSearch,
  spendingMonth,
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
  footerAction,
  children,
}: Controls & { footerAction?: ReactNode; children: ReactNode }) {
  const previous = shiftSpendingMonth(month, -1);
  const following = shiftSpendingMonth(month, 1);
  const changeMonth = (next: string) => onSelection({ month: next, includePending });

  return (
    <div className="spending-analysis">
      <header className="spending-heading">
        <h1>分析</h1>
        <div className="spending-controls">
          <fieldset className="spending-month">
            <legend>表示する月</legend>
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
            <SpendingMonthPicker month={month} onChange={changeMonth} />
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
          </fieldset>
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
      {footerAction && <div className="spending-footer">{footerAction}</div>}
    </div>
  );
}

const calendarMonths = Array.from({ length: 12 }, (_, index) => index + 1);

function SpendingMonthPicker({
  month,
  onChange,
}: {
  month: string;
  onChange: (month: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [currentMonth, setCurrentMonth] = useState("");
  const monthInput = useId();
  function apply(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    const year = fields.get("year");
    const monthNumber = fields.get("month");
    if (typeof year !== "string" || typeof monthNumber !== "string") return;
    const selection = spendingMonth(
      `${year.normalize("NFKC").trim()}-${monthNumber.padStart(2, "0")}`,
    );
    if (!selection) return;
    setOpen(false);
    if (selection !== month) onChange(selection);
  }
  return (
    <Dialog.Root
      open={open}
      onOpenChange={(next) => {
        if (next) setCurrentMonth(japanMonth(new Date()));
        setOpen(next);
      }}
    >
      <Dialog.Trigger
        className="spending-current-month"
        aria-label={`表示する月を選ぶ（${monthLabel(month)}）`}
      >
        <span aria-live="polite">{monthLabel(month)}</span>
        <ChevronDown size={14} aria-hidden="true" />
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="dialog-popup spending-month-dialog">
          <div className="dialog-header">
            <Dialog.Title>表示する月を選ぶ</Dialog.Title>
            <Dialog.Close className="icon-button" aria-label="閉じる">
              <X size={20} aria-hidden="true" />
            </Dialog.Close>
          </div>
          {open && (
            <form className="dialog-form" onSubmit={apply}>
              <div className="spending-month-fields">
                <label>
                  年
                  <input
                    name="year"
                    inputMode="numeric"
                    autoComplete="off"
                    defaultValue={month.slice(0, 4)}
                    pattern="[1-9１-９][0-9０-９]{3}"
                    required
                  />
                </label>
                <div>
                  <label htmlFor={monthInput}>月</label>
                  <select
                    id={monthInput}
                    name="month"
                    defaultValue={String(Number(month.slice(5)))}
                  >
                    {calendarMonths.map((value) => (
                      <option key={value} value={value}>
                        {value}月
                      </option>
                    ))}
                  </select>
                </div>
              </div>
              <div className="confirm-dialog-actions">
                {month !== currentMonth && (
                  <Dialog.Close
                    type="button"
                    className="button button-soft"
                    onClick={() => onChange(currentMonth)}
                  >
                    今月
                  </Dialog.Close>
                )}
                <button type="submit" className="button button-primary">
                  表示
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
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
  const series = spendingSeries(
    months ?? spendingMonths(month),
    labeledRows,
    colors,
    categories?.map(({ id }) => id),
  );
  const selected = series.find((row) => row.month === month);
  const titleId = useId();
  if (!selected) return null;
  const hasAdjustments = selected.expenseYen > 0 && selected.refundYen > 0;
  const hasOmittedPending = includePending && pendingWithoutItemsCount > 0;
  return (
    <div className="spending-cards">
      <section className="spending-card" aria-labelledby={titleId}>
        <div className="spending-card-heading">
          <h2 id={titleId}>カテゴリ別</h2>
          <div className="spending-totals" aria-hidden={!hasAdjustments || undefined}>
            <span className="spending-refund">
              {hasAdjustments ? `返金・値引き ${formatYen(-selected.refundYen)}` : "\u00a0"}
            </span>
            <b>{hasAdjustments ? `差引 ${formatYen(selected.amountYen)}` : "\u00a0"}</b>
          </div>
        </div>
        <div className="spending-month-breakdown">
          <Donut householdId={householdId} data={selected} includePending={includePending} />
          <div
            className="spending-legend-preview"
            data-count={Math.min(5, selected.categories.length)}
          >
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
            {selected.categories.length > 2 && (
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
            )}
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
      {hasOmittedPending && (
        <Link
          className="spending-coverage"
          to="/households/$householdId/ledger"
          params={{ householdId }}
          search={{
            fromMonth: month,
            toMonth: month,
            reviewStatusFilter: "PENDING",
          }}
        >
          品目のない未確認の会計{pendingWithoutItemsCount}件は集計外
          <ChevronRight size={16} aria-hidden="true" />
        </Link>
      )}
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
    (a, b) => b.expenseYen - a.expenseYen || b.refundYen - a.refundYen,
  );
  return (
    <ul
      className={summary ? "spending-legend spending-legend-summary" : "spending-legend"}
      aria-label="カテゴリ別の支出と割合"
    >
      {(summary ? categories.slice(0, 4) : categories).map((row) => (
        <li key={row.key}>
          <Link
            className="spending-category"
            to="/households/$householdId/ledger"
            params={{ householdId }}
            search={spendingLedgerSearch(data.month, row.categoryId, includePending)}
          >
            <span className="spending-swatch" style={categoryColor(row)} aria-hidden="true" />
            <span
              className="spending-category-name"
              title={summary ? (row.categoryName ?? "未分類") : undefined}
            >
              {row.categoryName ?? "未分類"}
            </span>
            <span className="spending-category-values">
              {row.expenseYen === 0 && row.refundYen > 0 ? (
                <>
                  <strong>{formatYen(-row.refundYen)}</strong>
                  <span>返金・値引き</span>
                </>
              ) : row.expenseYen === 0 ? (
                <strong>{formatYen(0)}</strong>
              ) : (
                <>
                  <strong>{formatYen(row.expenseYen)}</strong>
                  <span>{expenseShare(row.expenseYen, data.expenseYen)}</span>
                  {row.refundYen > 0 && (
                    <small className={summary ? "spending-legend-refund" : undefined}>
                      <span className="spending-visually-hidden">返金・値引き </span>
                      {formatYen(-row.refundYen)}
                    </small>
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
          <>
            <p className="spending-month-detail">
              {data.expenseYen > 0 && (
                <span>
                  支出 <b>{formatYen(data.expenseYen)}</b>
                </span>
              )}
              {data.refundYen > 0 && (
                <span>
                  返金・値引き <b>{formatYen(-data.refundYen)}</b>
                </span>
              )}
              {data.expenseYen > 0 && data.refundYen > 0 && (
                <span>
                  差引 <b>{formatYen(data.amountYen)}</b>
                </span>
              )}
            </p>
            <CategoryLinks householdId={householdId} data={data} includePending={includePending} />
          </>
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
  const refundOnly = data.expenseYen === 0 && data.refundYen > 0;
  const empty = !data.expenseYen && !data.refundYen;
  return (
    <div className="spending-donut" data-empty={empty || undefined}>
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
            <title>{`${row.categoryName ?? "未分類"} ${formatYen(row.expenseYen)}（${expenseShare(row.expenseYen, data.expenseYen)}）`}</title>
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
      <div className="spending-donut-total" aria-hidden={empty || undefined}>
        <span>{empty ? "\u00a0" : refundOnly ? "返金・値引き" : "支出合計"}</span>
        <strong>
          {empty ? "\u00a0" : formatYen(refundOnly ? -data.refundYen : data.expenseYen)}
        </strong>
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
        <div className="spending-trend-legend">
          {maxExpense > 0 && <span>支出 ↑</span>}
          {maxRefund > 0 && <span className="spending-trend-refund-key">返金・値引き ↓</span>}
        </div>
      </div>
      <Dialog.Root<string>>
        {({ payload }) => {
          const active = series.find((entry) => entry.month === payload) ?? selected;
          return (
            <>
              <ol className="spending-trend-list" style={ratios}>
                {series.map((entry, index) => (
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
                      aria-label={trendMonthLabel(entry)}
                    >
                      <span className="spending-trend-year" aria-hidden="true">
                        {index === 0 || entry.month.endsWith("-01")
                          ? `${entry.month.slice(0, 4)}年`
                          : "\u00a0"}
                      </span>
                      <span>{Number(entry.month.slice(5))}月</span>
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

function trendMonthLabel(entry: SeriesMonth) {
  const month = monthLabel(entry.month);
  if (!entry.expenseYen && !entry.refundYen) return `${month}のカテゴリ・支出なし`;
  return [
    `${month}のカテゴリ`,
    entry.expenseYen > 0 && `支出 ${formatYen(entry.expenseYen)}`,
    entry.refundYen > 0 && `返金・値引き ${formatYen(-entry.refundYen)}`,
    entry.expenseYen > 0 && entry.refundYen > 0 && `差引 ${formatYen(entry.amountYen)}`,
  ]
    .filter(Boolean)
    .join("・");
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
