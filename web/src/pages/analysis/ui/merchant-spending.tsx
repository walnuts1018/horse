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
          <MerchantRows
            key={`${householdId}:${month}:${includePending}`}
            householdId={householdId}
            month={month}
            includePending={includePending}
            label={label}
            merchants={result.data}
          />
        ) : (
          <p className="spending-empty">この月の店舗別集計はありません</p>
        ))}
    </details>
  );
}

const normalize = (value: string) => value.normalize("NFKC").toLocaleLowerCase("ja").trim();

type Merchant = z.infer<typeof merchantSpending>["merchants"][number];

function MerchantRows({
  householdId,
  month,
  includePending,
  label,
  merchants,
}: {
  householdId: string;
  month: string;
  includePending: boolean;
  label: string;
  merchants: Merchant[];
}) {
  const [filter, setFilter] = useState("");
  const search = normalize(filter);
  const shown = search
    ? merchants.filter((merchant) => normalize(merchant.name || "店舗未入力").includes(search))
    : merchants;
  return (
    <>
      {merchants.length > 8 && (
        <label className={css.search}>
          店舗名で絞り込む
          <input
            type="search"
            value={filter}
            onChange={(event) => setFilter(event.currentTarget.value)}
          />
        </label>
      )}
      {shown.length > 0 ? (
        <ul className={css.rows} aria-labelledby={label}>
          {shown.map(({ name, amount_yen }) => (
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
                <span className={css.amount}>
                  <strong>{formatYen(amount_yen)}</strong>
                  {amount_yen < 0 && <small>返金超過</small>}
                </span>
                <ChevronRight size={16} aria-hidden="true" />
              </Link>
            </li>
          ))}
        </ul>
      ) : (
        <output className="spending-empty">一致する店舗はありません</output>
      )}
    </>
  );
}
