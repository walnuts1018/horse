import { BookOpen } from "lucide-react";
import { useState } from "react";

import type { Household, UnmatchedObservation } from "../../../shared/api";
import type { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";

import { formatYen } from "../../../shared/lib";
import { EmptyState, InlineError } from "../../../shared/ui";
import { useObservationDirtyState } from "../model/observation-dirty";
import { IgnoreObservationDialog } from "./ignore-observation-dialog";
import { ObservationLinker } from "./observation-linker";

import styles from "./ledger-search.module.css";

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
  const [ignoreTarget, setIgnoreTarget] = useState<UnmatchedObservation | null>(null);
  const reportObservationDirty = useObservationDirtyState(onUnsavedChanges);

  return (
    <section className="panel ledger-list">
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
              <EmptyState compact icon={<BookOpen />} title="一致候補がありません" />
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
                    {observation.__typename === "ConfirmedObservation"
                      ? "照合済み"
                      : observation.ignored
                        ? "除外済み"
                        : "未照合"}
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
                  ファイルを開く
                </a>
                {observation.__typename === "UnmatchedObservation" && !observation.ignored && (
                  <div className="observation-row-actions">
                    <ObservationLinker
                      household={household}
                      observation={observation}
                      onConfirmed={unmatched.refresh}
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
