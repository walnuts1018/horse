import { useCallback } from "react";

import { InlineError } from "../../../shared/ui";

import styles from "./ledger-search.module.css";

export function LedgerConnectionFooter({
  hasNextPage,
  cursor,
  busy,
  error,
  loadMore,
  refresh,
}: {
  hasNextPage: boolean;
  cursor: string | null;
  busy: boolean;
  error: string;
  loadMore: () => void;
  refresh: () => void;
}) {
  const observeEnd = useCallback(
    (node: HTMLDivElement | null) => {
      if (node === null || !hasNextPage || cursor === null || busy || error) return;

      let watching = true;
      const observer = new IntersectionObserver(
        (entries) => {
          if (!watching || !entries.some(({ isIntersecting }) => isIntersecting)) return;
          watching = false;
          observer.disconnect();
          loadMore();
        },
        { rootMargin: "0px 0px 320px" },
      );
      observer.observe(node);
      return () => {
        watching = false;
        observer.disconnect();
      };
    },
    [busy, cursor, error, hasNextPage, loadMore],
  );

  if (error) {
    return (
      <>
        <InlineError message={error} />
        <div className={styles.more}>
          <button
            className="button button-soft"
            type="button"
            disabled={busy}
            onClick={hasNextPage ? loadMore : refresh}
          >
            取得を再試行
          </button>
        </div>
      </>
    );
  }

  if (!hasNextPage && !busy) return null;
  return (
    <div className={styles.more} ref={observeEnd}>
      <span role="status">{busy ? "読み込み中" : ""}</span>
    </div>
  );
}
