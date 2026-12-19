import type { SettlementActivityEntry } from "../model/settlement-activity";

import { formatTokyoDate } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { formatSettlementYen, settlementPeriodLabel } from "../model/settlement-view";

const activityLabels = {
  SHARED_DEPOSIT: "共用への入金",
  SETTLEMENT_TRANSFER: "精算送金",
  LOAN: "貸付",
  REPAYMENT: "返済",
  GIFT: "贈与",
  "%future added value": "送金",
} satisfies Record<SettlementActivityEntry["kind"], string>;

const activityDate = new Intl.DateTimeFormat("ja-JP", {
  timeZone: "Asia/Tokyo",
  month: "numeric",
  day: "numeric",
});

export function SettlementLedger({
  entries,
  error,
  moreError,
  loading,
  more,
  loadingMore,
  loadMore,
  retry,
}: {
  entries: SettlementActivityEntry[];
  error: boolean;
  moreError: boolean;
  loading: boolean;
  more: boolean;
  loadingMore: boolean;
  loadMore: () => void;
  retry: () => void;
}) {
  const months = new Map<string, SettlementActivityEntry[]>();
  const seen = new Set<string>();
  for (const entry of entries) {
    if (seen.has(entry.id)) continue;
    seen.add(entry.id);
    const month = formatTokyoDate(entry.occurredAt).slice(0, 7);
    const group = months.get(month);
    if (group) group.push(entry);
    else months.set(month, [entry]);
  }

  return (
    <section className="panel settlement-activity" aria-labelledby="settlement-activity-title">
      <h2 id="settlement-activity-title">入出金履歴</h2>
      {loading && <output>読み込み中…</output>}
      {!loading && !error && !entries.length && <p>履歴がありません</p>}
      {[...months].map(([month, records]) => (
        <section key={month} aria-labelledby={`settlement-activity-${month}`}>
          <h3 id={`settlement-activity-${month}`}>{settlementPeriodLabel(month)}</h3>
          <ul>
            {records.map((entry) => (
              <li className="settlement-activity-row" key={entry.id}>
                <div className="settlement-activity-detail">
                  <div className="settlement-activity-title">
                    <b>{activityLabels[entry.kind]}</b>
                    <time dateTime={entry.occurredAt}>
                      {activityDate.format(new Date(entry.occurredAt))}
                    </time>
                    {entry.state === "CANCELLED" ? (
                      <span className="settlement-state">取消済み</span>
                    ) : entry.kind === "SETTLEMENT_TRANSFER" && !entry.affectsSettlement ? (
                      <span className="settlement-state">精算対象外</span>
                    ) : null}
                  </div>
                  {(entry.fromMemberName || entry.toMemberName) && (
                    <span>
                      {entry.fromMemberName || "送金元"}
                      {entry.toMemberName ? `から${entry.toMemberName}へ` : ""}
                    </span>
                  )}
                  {entry.description && (
                    <span className="settlement-activity-description">{entry.description}</span>
                  )}
                </div>
                <strong className="settlement-number">
                  {formatSettlementYen(entry.amountYen)}
                </strong>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {error && (
        <div className="settlement-activity-controls">
          <InlineError
            message={moreError ? "続きの履歴を取得できませんでした" : "履歴を取得できませんでした"}
          />
          {!moreError && (
            <button className="text-button" type="button" onClick={retry}>
              再試行
            </button>
          )}
        </div>
      )}
      {more && (
        <div className="settlement-activity-controls">
          <button className="text-button" type="button" disabled={loadingMore} onClick={loadMore}>
            {loadingMore ? "読み込み中…" : moreError ? "続きの取得を再試行" : "さらに表示"}
          </button>
        </div>
      )}
    </section>
  );
}
