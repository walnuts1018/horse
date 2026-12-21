import { Pencil, Undo2 } from "lucide-react";
import { useId, useRef, useState } from "react";

import type { Household } from "../../../shared/api";
import type {
  ActivityFilter,
  ActivitySearch,
  SettlementActivityEntry,
} from "../model/settlement-activity";

import { formatTokyoDate } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { activitySearchActive, defaultActivitySearch } from "../model/settlement-activity";
import { formatSettlementYen, settlementPeriodLabel } from "../model/settlement-view";
import { SettlementActivityFilters } from "./settlement-activity-filters";
import { SettlementTransferRevision } from "./settlement-transfer-revision";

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
  household,
  filter,
  onFilter,
  search,
  onSearch,
  onRevised,
  entries,
  error,
  moreError,
  loading,
  more,
  loadingMore,
  loadMore,
  retry,
}: {
  household: Household;
  filter: ActivityFilter;
  onFilter: (filter: ActivityFilter) => void;
  search: ActivitySearch;
  onSearch: (search: ActivitySearch) => void;
  onRevised: (action: "update" | "cancel", entry: SettlementActivityEntry) => void;
  entries: SettlementActivityEntry[];
  error: boolean;
  moreError: boolean;
  loading: boolean;
  more: boolean;
  loadingMore: boolean;
  loadMore: () => void;
  retry: () => void;
}) {
  const [revision, setRevision] = useState<{
    entry: SettlementActivityEntry;
    action: "update" | "cancel";
    trigger: HTMLElement;
  } | null>(null);
  const rowBase = useId();
  const activityKind = useRef<HTMLSelectElement>(null);
  const filtered = filter !== "" || activitySearchActive(search);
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
      <div className="settlement-activity-heading">
        <h2 id="settlement-activity-title">入出金履歴</h2>
        <div className="settlement-activity-controls">
          <select
            ref={activityKind}
            aria-label="入出金の種類で絞り込む"
            value={filter}
            onChange={(event) => {
              const kind = event.currentTarget.value;
              switch (kind) {
                case "":
                case "SHARED_DEPOSIT":
                case "SETTLEMENT_TRANSFER":
                case "GIFT":
                case "LOAN":
                case "REPAYMENT":
                  onFilter(kind);
                  break;
              }
            }}
          >
            <option value="">すべての入出金</option>
            <option value="SHARED_DEPOSIT">共用への入金</option>
            <option value="SETTLEMENT_TRANSFER">精算送金</option>
            <option value="GIFT">贈与</option>
            <option value="LOAN">貸付</option>
            <option value="REPAYMENT">返済</option>
          </select>
          <SettlementActivityFilters household={household} search={search} onSearch={onSearch} />
        </div>
      </div>
      {loading && <output>読み込み中…</output>}
      {!loading &&
        !error &&
        !entries.length &&
        (filtered ? (
          <div className="settlement-activity-controls">
            <output>条件に一致する履歴はありません</output>
            <button
              className="text-button"
              type="button"
              onClick={() => {
                activityKind.current?.focus();
                onFilter("");
                onSearch(defaultActivitySearch);
              }}
            >
              絞り込みを解除
            </button>
          </div>
        ) : (
          <p>履歴がありません</p>
        ))}
      {[...months].map(([month, records]) => (
        <section key={month} aria-labelledby={`settlement-activity-${month}`}>
          <h3 id={`settlement-activity-${month}`}>{settlementPeriodLabel(month)}</h3>
          <ul>
            {records.map((entry) => (
              <li className="settlement-activity-row" key={entry.id}>
                <div className="settlement-activity-detail" id={`${rowBase}-${entry.id}`}>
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
                </div>
                <div className="settlement-activity-trailing">
                  <strong className="settlement-number">
                    {formatSettlementYen(entry.amountYen)}
                  </strong>
                  {entry.editable && entry.state === "ACTIVE" && (
                    <div className="settlement-activity-actions">
                      {entry.kind !== "REPAYMENT" && (
                        <button
                          className="icon-button"
                          type="button"
                          aria-label={`${activityLabels[entry.kind]}を編集`}
                          aria-describedby={`${rowBase}-${entry.id}`}
                          onClick={(event) =>
                            setRevision({ entry, action: "update", trigger: event.currentTarget })
                          }
                        >
                          <Pencil size={16} aria-hidden="true" />
                        </button>
                      )}
                      <button
                        className="icon-button"
                        type="button"
                        aria-label={`${activityLabels[entry.kind]}を取り消す`}
                        aria-describedby={`${rowBase}-${entry.id}`}
                        onClick={(event) =>
                          setRevision({ entry, action: "cancel", trigger: event.currentTarget })
                        }
                      >
                        <Undo2 size={16} aria-hidden="true" />
                      </button>
                    </div>
                  )}
                </div>
                {entry.description && (
                  <span className="settlement-activity-description">{entry.description}</span>
                )}
              </li>
            ))}
          </ul>
        </section>
      ))}
      {revision && (
        <SettlementTransferRevision
          household={household}
          entry={revision.entry}
          action={revision.action}
          trigger={revision.trigger}
          onClose={() => setRevision(null)}
          onReload={retry}
          onSaved={(action) => onRevised(action, revision.entry)}
        />
      )}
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
