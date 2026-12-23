import { BookOpen, ExternalLink } from "lucide-react";
import { useRef, useState } from "react";

import type { Household, UnmatchedObservation } from "../../../shared/api";
import type { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";

import { formatRecordedAmountYen, formatRecordedDate, formatTokyoDate } from "../../../shared/lib";
import { EmptyState, InlineError } from "../../../shared/ui";
import { sourceLabels } from "../model/ledger-search";
import { useObservationDirtyState } from "../model/observation-dirty";
import { IgnoreObservationDialog } from "./ignore-observation-dialog";
import { ObservationLinker } from "./observation-linker";

import styles from "./ledger-search.module.css";

const observationSourceLabels = { ...sourceLabels, UNKNOWN: "種別不明" };

export function ObservationLedger({
  household,
  unmatched,
  onUnsavedChanges,
}: {
  household: Household;
  unmatched: ReturnType<typeof useUnmatchedObservations>;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const [notice, setNotice] = useState("");
  const list = useRef<HTMLElement>(null);
  const [ignoreTarget, setIgnoreTarget] = useState<UnmatchedObservation | null>(null);
  const reportObservationDirty = useObservationDirtyState(onUnsavedChanges);

  return (
    <section className="panel ledger-list" aria-label="明細一覧" ref={list} tabIndex={-1}>
      {notice && <output aria-live="polite">{notice}</output>}
      {unmatched.loading && unmatched.observations.length === 0 ? (
        <div className="skeleton-list">
          <i />
          <i />
          <i />
        </div>
      ) : (
        <>
          {unmatched.error && (
            <>
              <InlineError message={unmatched.error} />
              <div className={styles.more}>
                <button
                  className="button button-soft"
                  type="button"
                  disabled={unmatched.loading}
                  onClick={unmatched.refresh}
                >
                  {unmatched.loading ? "読み込み中" : "再試行"}
                </button>
              </div>
            </>
          )}
          {unmatched.observations.length === 0 ? (
            unmatched.error ? null : (
              <EmptyState compact icon={<BookOpen />} title="未照合の明細はありません" />
            )
          ) : (
            unmatched.observations.map((observation) => (
              <div
                className="ledger-entry observation-entry"
                key={`${observation.documentId}-${observation.sourceReference}`}
              >
                <div className="purchase-description">
                  <b>{observation.merchant || "店舗未入力"}</b>
                  {(observation.occurredAt || observation.occurredOn) && (
                    <time dateTime={observation.occurredAt ?? observation.occurredOn ?? undefined}>
                      {formatRecordedDate(observation.occurredAt, observation.occurredOn)}
                    </time>
                  )}
                  <span>
                    {observationSourceLabels[observation.sourceKind]}
                    {observation.orderId ? ` · 注文 ${observation.orderId}` : ""}
                    {observation.transactionId ? ` · 取引 ${observation.transactionId}` : ""}
                  </span>
                </div>
                <div className="purchase-meta">
                  <b>{formatRecordedAmountYen(observation.reportedAmountYen)}</b>
                  <span>
                    {observation.__typename === "ConfirmedObservation"
                      ? "照合済み"
                      : observation.ignored
                        ? "除外済み"
                        : "未照合"}
                  </span>
                  {observation.__typename === "ConfirmedObservation" && (
                    <small>
                      {observation.purchase.merchant} ·{" "}
                      <time dateTime={observation.purchase.occurredAt}>
                        {formatTokyoDate(observation.purchase.occurredAt)}
                      </time>
                    </small>
                  )}
                </div>
                <a
                  className="text-button observation-attachment"
                  aria-label="添付を別タブで開く"
                  href={`/documents/${encodeURIComponent(observation.documentId)}/content`}
                  target="_blank"
                  rel="noreferrer"
                >
                  添付を開く <ExternalLink size={14} aria-hidden="true" />
                </a>
                {observation.__typename === "UnmatchedObservation" && !observation.ignored && (
                  <div className="observation-row-actions">
                    <ObservationLinker
                      household={household}
                      observation={observation}
                      onConfirmed={() => {
                        setNotice("明細を紐付けました。");
                        list.current?.focus();
                        unmatched.refresh();
                      }}
                      onDirtyChange={reportObservationDirty}
                    />
                    <button
                      type="button"
                      className="text-button"
                      aria-label={`「${observation.merchant || "店名なし"}」の明細を照合から除外`}
                      onClick={() => setIgnoreTarget(observation)}
                    >
                      除外
                    </button>
                  </div>
                )}
              </div>
            ))
          )}
        </>
      )}
      {unmatched.moreError && <InlineError message={unmatched.moreError} />}
      {unmatched.hasNextPage && (
        <div className={styles.more}>
          <button
            className="button button-soft"
            type="button"
            disabled={unmatched.loadingMore}
            onClick={unmatched.loadMore}
          >
            {unmatched.loadingMore ? "読み込み中" : "さらに読み込む"}
          </button>
        </div>
      )}
      {ignoreTarget && (
        <IgnoreObservationDialog
          householdId={household.id}
          observation={ignoreTarget}
          onClose={() => setIgnoreTarget(null)}
          onIgnored={() => {
            setIgnoreTarget(null);
            setNotice("明細を除外しました。");
            unmatched.refresh();
          }}
          onStateChanged={() => {
            setIgnoreTarget(null);
            unmatched.refresh();
          }}
        />
      )}
    </section>
  );
}
