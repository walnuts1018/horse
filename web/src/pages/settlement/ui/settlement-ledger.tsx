import type { Household, LedgerEntry } from "../../../shared/api";

import { InlineError } from "../../../shared/ui";
import { formatSettlementYen } from "../model/settlement-view";

const ledgerKindLabels: Record<string, string> = {
  FUNDING: "入金",
  ADVANCE: "立て替え",
  LOAN: "貸付",
  REPAYMENT: "返済",
  GIFT: "贈与",
};

export function SettlementLedger({
  household,
  entries,
  error,
  hasNextPage,
  loadingMore,
  onLoadMore,
}: {
  household: Household;
  entries: LedgerEntry[];
  error: string;
  hasNextPage: boolean;
  loadingMore: boolean;
  onLoadMore: () => void;
}) {
  const ledgerEntries = entries.filter((entry) =>
    ["FUNDING", "TRANSFER", "ADVANCE", "LOAN", "REPAYMENT", "GIFT"].includes(entry.kind),
  );

  if (!ledgerEntries.length && !hasNextPage && !error) return null;

  return (
    <>
      <div className="section-heading">
        <h2>入出金履歴</h2>
      </div>
      <section className="panel ledger-panel">
        {ledgerEntries.map((entry) => (
          <div className="funding-entry" key={entry.id}>
            <div>
              <b>{entry.description || ledgerKindLabels[entry.kind] || "送金"}</b>
              {entry.fromMemberId && entry.toMemberId && (
                <small>
                  {household.members.find((member) => member.id === entry.fromMemberId)
                    ?.displayName ?? "送金元"}
                  から
                  {household.members.find((member) => member.id === entry.toMemberId)
                    ?.displayName ?? "送金先"}
                  へ
                </small>
              )}
              <small>
                {new Date(entry.occurredAt).toLocaleDateString("ja-JP", { timeZone: "Asia/Tokyo" })}
              </small>
            </div>
            <strong>{formatSettlementYen(entry.amountYen)}</strong>
          </div>
        ))}
        {error && <InlineError message={error} />}
        {hasNextPage && (
          <button className="text-button" type="button" disabled={loadingMore} onClick={onLoadMore}>
            {loadingMore ? "読み込み中" : "さらに記録を表示"}
          </button>
        )}
      </section>
    </>
  );
}
