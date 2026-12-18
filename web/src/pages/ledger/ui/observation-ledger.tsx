import { BookOpen } from "lucide-react";

import type { Household } from "../../../shared/api";
import type { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";

import { EmptyState, InlineError } from "../../../shared/ui";
import { useObservationDirtyState } from "../model/observation-dirty";
import { ObservationLinker } from "./observation-linker";

import styles from "./ledger-search.module.css";
import { formatYen } from "../../../shared/lib";



export function ObservationLedger({
  household,
  unmatched,
  onUnsavedChanges,
}: {
  household: Household;
  unmatched: ReturnType<typeof useUnmatchedObservations>;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const reportObservationDirty = useObservationDirtyState(onUnsavedChanges);

  return (
    <section className="panel ledger-list">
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
              <EmptyState compact icon={<BookOpen />} title="照合候補がありません" />
            )
          ) : (
            unmatched.observations.map((observation) => (
              <div
                className="ledger-entry"
                key={`${observation.documentId}-${observation.sourceReference}`}
              >
                <div className="merchant-icon">{observation.sourceKind.slice(0, 1)}</div>
                <div className="purchase-description">
                  <b>{observation.merchant || "店舗未入力"}</b>
                  <span>
                    {observation.sourceKind} · {observation.sourceReference}
                    {observation.orderId ? ` · 注文 ${observation.orderId}` : ""}
                    {observation.transactionId ? ` · 取引 ${observation.transactionId}` : ""}
                  </span>
                </div>
                <div className="purchase-meta">
                  <b>{formatYen(observation.amountYen)}</b>
                  <span>
                    {observation.__typename === "ConfirmedObservation" ? "照合済み" : "未照合"}
                  </span>
                  {observation.__typename === "ConfirmedObservation" && (
                    <small>
                      {observation.purchase.merchant} ·{" "}
                      {new Date(observation.purchase.occurredAt).toLocaleDateString("ja-JP")}
                    </small>
                  )}
                </div>
                <a
                  href={`/documents/${encodeURIComponent(observation.documentId)}/content`}
                  target="_blank"
                  rel="noreferrer"
                >
                  原本を開く
                </a>
                {observation.__typename === "UnmatchedObservation" && (
                  <ObservationLinker
                    household={household}
                    observation={observation}
                    onConfirmed={unmatched.refresh}
                    onDirtyChange={reportObservationDirty}
                  />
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
    </section>
  );
}
