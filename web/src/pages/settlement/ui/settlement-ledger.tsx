import { Menu } from "@base-ui/react/menu";
import { Ellipsis, Pencil, Undo2 } from "lucide-react";
import { useCallback, useId, useRef, useState } from "react";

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
  const clearAll = () => {
    activityKind.current?.focus();
    onFilter("");
    onSearch(defaultActivitySearch);
  };
  const observeHistoryEnd = useCallback(
    (node: HTMLDivElement | null) => {
      if (!node || !more || loadingMore || error) return;
      let active = true;
      const observer = new IntersectionObserver(
        (records) => {
          if (!active || !records.some(({ isIntersecting }) => isIntersecting)) return;
          active = false;
          observer.disconnect();
          loadMore();
        },
        { rootMargin: "0px 0px 240px" },
      );
      observer.observe(node);
      return () => {
        active = false;
        observer.disconnect();
      };
    },
    [error, loadMore, loadingMore, more],
  );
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
            <option value="">すべて</option>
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
            <button className="text-button" type="button" onClick={clearAll}>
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
              <li
                className="settlement-activity-row"
                data-cancelled={entry.state === "CANCELLED" || undefined}
                key={entry.id}
              >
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
                    <span className="settlement-activity-direction">
                      {entry.fromMemberName || "送金元不明"}
                      {entry.kind === "SHARED_DEPOSIT"
                        ? " → 共用口座"
                        : entry.toMemberName && <> → {entry.toMemberName}</>}
                    </span>
                  )}
                </div>
                <div className="settlement-activity-trailing">
                  <strong className="settlement-number">
                    {formatSettlementYen(entry.amountYen)}
                  </strong>
                  {entry.editable && entry.state === "ACTIVE" && (
                    <SettlementActivityMenu
                      entry={entry}
                      descriptionId={`${rowBase}-${entry.id}`}
                      onAction={(action, trigger) => setRevision({ entry, action, trigger })}
                    />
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
          <button
            className="text-button"
            type="button"
            disabled={loadingMore}
            onClick={moreError ? loadMore : retry}
          >
            {moreError ? "続きの取得を再試行" : "再試行"}
          </button>
        </div>
      )}
      {more && !error && (
        <div ref={observeHistoryEnd} className="settlement-activity-end">
          <output>{loadingMore ? "過去の入出金を読み込み中…" : ""}</output>
        </div>
      )}
    </section>
  );
}

function SettlementActivityMenu({
  entry,
  descriptionId,
  onAction,
}: {
  entry: SettlementActivityEntry;
  descriptionId: string;
  onAction: (action: "update" | "cancel", trigger: HTMLElement) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const choose = (action: "update" | "cancel") => {
    if (trigger.current) onAction(action, trigger.current);
  };
  return (
    <Menu.Root>
      <Menu.Trigger
        ref={trigger}
        className="icon-button settlement-activity-menu-trigger"
        aria-label={`${activityLabels[entry.kind]}の操作`}
        aria-describedby={descriptionId}
      >
        <Ellipsis size={18} aria-hidden="true" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner className="floating-positioner" align="end" sideOffset={4}>
          <Menu.Popup className="household-menu settlement-activity-menu">
            {entry.kind !== "REPAYMENT" && (
              <Menu.Item onClick={() => choose("update")}>
                <Pencil size={16} aria-hidden="true" />
                編集
              </Menu.Item>
            )}
            <Menu.Item onClick={() => choose("cancel")}>
              <Undo2 size={16} aria-hidden="true" />
              記録を取り消す
            </Menu.Item>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
