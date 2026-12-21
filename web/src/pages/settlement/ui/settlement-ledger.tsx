import { Menu } from "@base-ui/react/menu";
import { Ellipsis, Pencil, Undo2, X } from "lucide-react";
import { useCallback, useId, useRef, useState, type ReactNode } from "react";

import type { Household } from "../../../shared/api";
import type {
  ActivityFilter,
  ActivitySearch,
  SettlementActivityEntry,
} from "../model/settlement-activity";

import { formatTokyoDate } from "../../../shared/lib";
import { EditSurface, InlineError } from "../../../shared/ui";
import {
  activitySearchActive,
  defaultActivitySearch,
  useSettlementActivity,
} from "../model/settlement-activity";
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

type ActivityFeed = Omit<ReturnType<typeof useSettlementActivity>, "refresh">;

export function SettlementLedger({
  household,
  filter,
  onFilter,
  search,
  onSearch,
  onRevised,
  ...feed
}: {
  household: Household;
  filter: ActivityFilter;
  onFilter: (filter: ActivityFilter) => void;
  search: ActivitySearch;
  onSearch: (search: ActivitySearch) => void;
  onRevised: (action: "update" | "cancel", entry: SettlementActivityEntry) => void;
} & ActivityFeed) {
  const [revision, setRevision] = useState<{
    entry: SettlementActivityEntry;
    action: "update" | "cancel";
    trigger: HTMLElement;
  } | null>(null);
  const activityKind = useRef<HTMLSelectElement>(null);
  const activityHeading = useRef<HTMLHeadingElement>(null);
  const filtered = filter !== "" || activitySearchActive(search);
  const clearAll = () => {
    activityKind.current?.focus();
    onFilter("");
    onSearch(defaultActivitySearch);
  };
  return (
    <section className="panel settlement-activity" aria-labelledby="settlement-activity-title">
      <div className="settlement-activity-heading">
        <h2 id="settlement-activity-title" ref={activityHeading} tabIndex={-1}>
          入出金履歴
        </h2>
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
      <SettlementActivityTimeline
        {...feed}
        onAction={(entry, action, trigger) => setRevision({ entry, action, trigger })}
        empty={
          filtered ? (
            <div className="settlement-activity-controls">
              <output>条件に一致する履歴はありません</output>
              <button className="text-button" type="button" onClick={clearAll}>
                絞り込みを解除
              </button>
            </div>
          ) : (
            <p>履歴がありません</p>
          )
        }
      />
      <SettlementCancellationHistory householdId={household.id} />
      {revision && (
        <SettlementTransferRevision
          household={household}
          entry={revision.entry}
          action={revision.action}
          trigger={revision.trigger}
          onClose={() => setRevision(null)}
          onReload={feed.retry}
          fallbackFocus={() => activityHeading.current}
          onSaved={(action) => onRevised(action, revision.entry)}
        />
      )}
    </section>
  );
}

function SettlementCancellationHistory({ householdId }: { householdId: string }) {
  const [open, setOpen] = useState(false);
  const title = useRef<HTMLHeadingElement>(null);
  return (
    <EditSurface.Root open={open} onOpenChange={setOpen}>
      <EditSurface.Trigger type="button" className="text-button settlement-audit-trigger">
        取消履歴
      </EditSurface.Trigger>
      <EditSurface.Portal>
        <EditSurface.Backdrop className="dialog-backdrop" />
        <EditSurface.Popup className="panel" initialFocus={title}>
          <div className="dialog-header">
            <EditSurface.Title ref={title} tabIndex={-1}>
              入出金の取消履歴
            </EditSurface.Title>
            <EditSurface.Close type="button" className="icon-button" aria-label="閉じる">
              <X size={18} aria-hidden="true" />
            </EditSurface.Close>
          </div>
          {open && <CancelledActivityTimeline householdId={householdId} />}
        </EditSurface.Popup>
      </EditSurface.Portal>
    </EditSurface.Root>
  );
}

function CancelledActivityTimeline({ householdId }: { householdId: string }) {
  const activity = useSettlementActivity(householdId, "", defaultActivitySearch, "cancelled");
  return <SettlementActivityTimeline {...activity} empty={<p>取り消した入出金はありません</p>} />;
}

function SettlementActivityTimeline({
  entries,
  error,
  moreError,
  loading,
  more,
  loadingMore,
  loadMore,
  retry,
  empty,
  onAction,
}: ActivityFeed & {
  empty: ReactNode;
  onAction?: (
    entry: SettlementActivityEntry,
    action: "update" | "cancel",
    trigger: HTMLElement,
  ) => void;
}) {
  const rowBase = useId();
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
    <div className="settlement-activity-timeline">
      {loading && <output>読み込み中…</output>}
      {!loading && !more && !error && !entries.length && empty}
      {[...months].map(([month, records]) => (
        <section key={month} aria-labelledby={`${rowBase}-${month}`}>
          <h3 id={`${rowBase}-${month}`}>{settlementPeriodLabel(month)}</h3>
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
                    {entry.state === "ACTIVE" &&
                    entry.kind === "SETTLEMENT_TRANSFER" &&
                    !entry.affectsSettlement ? (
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
                  {entry.editable && entry.state === "ACTIVE" && onAction && (
                    <SettlementActivityMenu
                      entry={entry}
                      descriptionId={`${rowBase}-${entry.id}`}
                      onAction={(action, trigger) => onAction(entry, action, trigger)}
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
    </div>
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
