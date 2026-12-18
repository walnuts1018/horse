import type { LedgerEntry } from "../../../shared/api";

import { japanMonth } from "../../../shared/lib";
import { formatTokyoDate } from "../model/format-tokyo-date";
import { yen } from "../model/format-yen";

const ledgerKindLabels: Partial<Record<string, string>> = {
  ADVANCE: "立て替え",
  FUNDING: "入金",
  LOAN: "貸し借り",
  REPAYMENT: "返済",
  GIFT: "贈与",
  CORRECTION: "訂正",
};

export function AnalysisLedgerPanel({
  entries,
  months,
  complete,
  hasMore = false,
  loadingMore = false,
  onLoadMore,
  error,
}: {
  entries: LedgerEntry[];
  months: string[];
  complete: boolean;
  hasMore?: boolean;
  loadingMore?: boolean;
  onLoadMore?: () => void;
  error: string;
}) {
  const firstMonth = months[0] ?? "";
  const lastMonth = months[months.length - 1] ?? firstMonth;
  const history = entries
    .filter((entry) => {
      if (entry.kind === "PURCHASE" || ledgerKindLabels[entry.kind] === undefined) return false;
      const month = japanMonth(new Date(entry.occurredAt));
      return month >= firstMonth && month <= lastMonth;
    })
    .slice(0, 6);

  return (
    <section className="panel analysis-ledger-panel">
      <div className="analysis-ledger-heading">
        <h2>立て替え・入金・精算</h2>
        <span>{firstMonth === lastMonth ? firstMonth : `${firstMonth}〜${lastMonth}`}</span>
      </div>
      {error ? (
        <p className="analysis-ledger-empty">履歴を最後まで取得できませんでした</p>
      ) : !complete && loadingMore ? (
        <p className="analysis-ledger-empty">履歴を取得中</p>
      ) : !complete && hasMore && onLoadMore ? (
        <div className="analysis-ledger-empty">
          <p>表示期間の履歴がまだ読み込まれていません。</p>
          <button type="button" className="text-button" onClick={onLoadMore}>
            さらに過去の履歴を読み込む
          </button>
        </div>
      ) : history.length === 0 ? (
        <p className="analysis-ledger-empty">この期間の記録はありません</p>
      ) : (
        <ul className="analysis-ledger-list">
          {history.map((entry) => (
            <li key={entry.id}>
              <time dateTime={entry.occurredAt}>{formatTokyoDate(entry.occurredAt)}</time>
              <span className="analysis-ledger-kind">{ledgerKindLabels[entry.kind]}</span>
              <span className="analysis-ledger-description">{entry.description}</span>
              <strong>{yen(entry.amountYen)}</strong>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
