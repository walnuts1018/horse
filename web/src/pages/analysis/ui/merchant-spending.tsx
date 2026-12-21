import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronRight } from "lucide-react";
import { useId, useState } from "react";
import { z } from "zod";

import { formatYen } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { spendingLedgerPeriod } from "../model/spending-analysis";

import css from "./merchant-spending.module.css";

const merchantSpending = z.object({
  merchants: z.array(z.object({ name: z.string(), amount_yen: z.number().int() })),
});

export function MerchantSpending({
  householdId,
  month,
  includePending,
}: {
  householdId: string;
  month: string;
  includePending: boolean;
}) {
  const [open, setOpen] = useState(false);
  const label = useId();
  const result = useQuery({
    queryKey: ["merchant-spending", householdId, month, includePending],
    enabled: open,
    queryFn: async ({ signal }) => {
      const params = new URLSearchParams({ month, include_pending: String(includePending) });
      const response = await fetch(
        "/purchases/merchant-spending/" + encodeURIComponent(householdId) + "?" + params,
        { signal },
      );
      if (!response.ok) throw new Error("店舗別の集計を読み込めませんでした。");
      return merchantSpending.parse(await response.json()).merchants;
    },
  });

  return (
    <details
      className={"spending-card " + css.panel}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary id={label} className={css.disclosure}>
        店舗別
        <ChevronDown size={18} aria-hidden="true" />
      </summary>
      {open &&
        (result.isPending ? (
          <output>集計中…</output>
        ) : result.isError ? (
          <div>
            <InlineError message="店舗別の集計を読み込めませんでした。" />
            <button
              className="button button-soft"
              type="button"
              onClick={() => void result.refetch()}
            >
              再読み込み
            </button>
          </div>
        ) : result.data.length ? (
          <ul className={css.rows} aria-labelledby={label}>
            {result.data.map(({ name, amount_yen }) => (
              <li key={name}>
                <Link
                  to="/households/$householdId/ledger"
                  params={{ householdId }}
                  search={{
                    ...spendingLedgerPeriod(month, includePending),
                    merchantFilter: name,
                  }}
                >
                  <span>{name || "店舗未入力"}</span>
                  <strong>{formatYen(amount_yen)}</strong>
                  <ChevronRight size={16} aria-hidden="true" />
                </Link>
              </li>
            ))}
          </ul>
        ) : (
          <p className="spending-empty">この月の店舗別集計はありません</p>
        ))}
    </details>
  );
}
