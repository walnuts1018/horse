import { useEffect, useState, type ReactNode } from "react";

import type { Purchase, PurchaseCorrection } from "../../../shared/api";

import { formatTokyoDateTimeLocal, formatYen } from "../../../shared/lib";
import { LedgerConnectionFooter } from "./ledger-connection-footer";

export function PurchaseCorrectionHistory({
  purchase,
  page,
  load,
  children,
}: {
  purchase: Purchase;
  page?: {
    loading: boolean;
    error: string;
    hasNextPage: boolean;
    after: string | null;
    corrections: PurchaseCorrection[];
  };
  load: (after?: string) => void;
  children: ReactNode;
}) {
  const adjustments = purchase.recordedAdjustments ?? [];
  const corrections = page?.corrections ?? [];
  const count = adjustments.length + corrections.length;
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (open && !page) load();
  }, [load, open, page]);

  return (
    <details
      className="ledger-correction-history"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>
        訂正履歴
        {count > 0 && page && !page.hasNextPage && <span>{count}件</span>}
      </summary>
      {children}
      {count > 0 && (
        <ul>
          {adjustments.map((adjustment) => (
            <li className="purchase-correction-entry" key={adjustment.id}>
              <span>{adjustment.reason || "会計の訂正"}</span>
              <b>{formatYen(adjustment.amountDeltaYen)}</b>
              <time dateTime={adjustment.occurredAt}>
                {formatTokyoDateTimeLocal(adjustment.occurredAt).slice(0, 10)}
              </time>
            </li>
          ))}
          {corrections.map((correction) => (
            <li className="purchase-correction-entry" key={correction.id}>
              <span>
                {correction.__typename === "PurchaseItemCorrection" ? "品目の返品" : "会計の訂正"}
              </span>
              <b>{formatYen(correction.amountDeltaYen)}</b>
              <small>{correction.reason}</small>
            </li>
          ))}
        </ul>
      )}
      {page && !page.loading && !page.error && count === 0 && <p>訂正はありません</p>}
      {page && (
        <LedgerConnectionFooter
          hasNextPage={page.hasNextPage}
          cursor={page.after}
          busy={page.loading}
          error={page.error}
          loadMore={() => load(page.after ?? undefined)}
          refresh={() => load()}
        />
      )}
    </details>
  );
}
