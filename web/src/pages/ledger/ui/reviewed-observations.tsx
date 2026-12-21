import { useInfiniteQuery } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { z } from "zod";

import { formatTokyoDate, formatYen } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";

const row = z.object({
  observation_id: z.string(),
  merchant: z.string(),
  occurred_at: z.string().nullable(),
  occurred_on: z.string().nullable(),
  amount_yen: z.number().int().nullable(),
  version: z.string(),
  linked_entity_kind: z.string().nullable(),
  linked_entity_id: z.string().nullable(),
  linked_purchase_merchant: z.string().nullable(),
  ignore_reason: z.string().nullable(),
});

const page = z.object({
  observations: z.array(row),
  next_cursor: z.string().nullable(),
});

type Observation = z.infer<typeof row>;

export function ReviewedObservations({
  householdId,
  view,
  onUnlinked,
}: {
  householdId: string;
  view: "linked" | "ignored";
  onUnlinked: () => void;
}) {
  const endpoint = "/purchases/observation-review/" + encodeURIComponent(householdId);
  const [target, setTarget] = useState<Observation | null>(null);
  const resultsRegion = useRef<HTMLElement>(null);
  const resultFeedback = useRef<HTMLDivElement>(null);
  const unlinkButton = useRef<HTMLButtonElement>(null);
  const focusResults = useRef(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [notice, setNotice] = useState("");
  const result = useInfiniteQuery({
    queryKey: ["reviewed-observations", householdId, view],
    initialPageParam: null as string | null,
    queryFn: async ({ pageParam, signal }) => {
      const params = new URLSearchParams({ state: view });
      if (pageParam) params.set("after", pageParam);
      const response = await fetch(endpoint + "?" + params, { signal });
      if (!response.ok) throw new Error("明細を読み込めませんでした。");
      return page.parse(await response.json());
    },
    getNextPageParam: (current) => current.next_cursor,
  });
  const observations = result.data?.pages.flatMap((current) => current.observations) ?? [];

  async function unlink() {
    if (saving || !target?.linked_entity_id) return;
    setSaving(true);
    setSaveError("");
    setNotice("");
    try {
      const response = await fetch(endpoint, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          observation_id: target.observation_id,
          ...(target.linked_entity_kind === "transfer"
            ? { transfer_id: target.linked_entity_id }
            : { purchase_id: target.linked_entity_id }),
          expected_version: target.version,
        }),
      });
      if (response.status === 409) {
        focusResults.current = true;
        setTarget(null);
        setSaveError("明細が更新されました。照合状態を確認して、もう一度選んでください。");
        await result.refetch();
        return;
      }
      if (!response.ok) throw new Error("照合を解除できませんでした。");
      onUnlinked();
      focusResults.current = true;
      setTarget(null);
      setNotice("未照合に戻しました。");
      await result.refetch();
    } catch {
      setSaveError("照合を解除できませんでした。");
    } finally {
      setSaving(false);
    }
  }

  return (
    <section
      ref={resultsRegion}
      tabIndex={-1}
      className="panel ledger-list"
      aria-label={view === "linked" ? "照合済み" : "除外済み"}
    >
      {result.isPending && <output>読み込み中…</output>}
      {result.isError && (
        <div>
          <InlineError message="明細を読み込めませんでした。" />
          <button type="button" className="text-button" onClick={() => void result.refetch()}>
            再試行
          </button>
        </div>
      )}
      {!result.isPending && !result.isError && observations.length === 0 && (
        <p>該当する明細がありません。</p>
      )}
      {(notice || (saveError && !target)) && (
        <div ref={resultFeedback} tabIndex={-1}>
          {notice && <output>{notice}</output>}
          {saveError && !target && <InlineError message={saveError} />}
        </div>
      )}
      {observations.map((entry) => (
        <div className="ledger-entry observation-entry" key={entry.observation_id}>
          <div className="purchase-description">
            <b>{entry.merchant || "店名なし"}</b>
            <span>
              {entry.occurred_at ? formatTokyoDate(entry.occurred_at) : entry.occurred_on}
            </span>
            {entry.linked_purchase_merchant && (
              <span>照合先: {entry.linked_purchase_merchant}</span>
            )}
            {entry.ignore_reason && <span>{entry.ignore_reason}</span>}
          </div>
          <div className="purchase-meta">
            {entry.amount_yen !== null && <b>{formatYen(entry.amount_yen)}</b>}
            {(entry.linked_entity_kind === "purchase" || entry.linked_entity_kind === "transfer") &&
              entry.linked_entity_id && (
                <button
                  type="button"
                  className="text-button"
                  onClick={(event) => {
                    unlinkButton.current = event.currentTarget;
                    focusResults.current = false;
                    setSaveError("");
                    setTarget(entry);
                  }}
                >
                  未照合に戻す
                </button>
              )}
          </div>
        </div>
      ))}
      {result.hasNextPage && (
        <button
          type="button"
          className="text-button"
          disabled={result.isFetchingNextPage}
          onClick={() => void result.fetchNextPage()}
        >
          {result.isFetchingNextPage ? "読み込み中…" : "さらに表示"}
        </button>
      )}
      <ConfirmDialog
        open={target !== null}
        onOpenChange={(open) => {
          if (!open && !saving) setTarget(null);
        }}
        title="この明細を未照合に戻しますか？"
        description={
          target?.linked_entity_kind === "transfer"
            ? "入出金の記録は残ります。"
            : "会計と添付ファイルは削除されません。"
        }
        confirmLabel="未照合に戻す"
        confirmDisabled={saving}
        cancelDisabled={saving}
        finalFocus={() =>
          focusResults.current || !unlinkButton.current?.isConnected
            ? (resultFeedback.current ?? resultsRegion.current)
            : unlinkButton.current
        }
        onConfirm={() => void unlink()}
      >
        {saveError && <InlineError message={saveError} />}
      </ConfirmDialog>
    </section>
  );
}
