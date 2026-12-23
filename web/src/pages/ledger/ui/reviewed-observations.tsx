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
type ReturnAction =
  | { kind: "restore" }
  | { kind: "unlink"; target: { purchase_id: string } | { transfer_id: string } };

function returnAction(view: "linked" | "ignored", observation: Observation): ReturnAction | null {
  if (view === "ignored") return { kind: "restore" };
  const id = observation.linked_entity_id;
  if (!id) return null;
  if (observation.linked_entity_kind === "purchase") {
    return { kind: "unlink", target: { purchase_id: id } };
  }
  if (observation.linked_entity_kind === "transfer") {
    return { kind: "unlink", target: { transfer_id: id } };
  }
  return null;
}

export function ReviewedObservations({
  householdId,
  view,
  onReturnedToUnmatched,
}: {
  householdId: string;
  view: "linked" | "ignored";
  onReturnedToUnmatched: () => void;
}) {
  const endpoint = "/purchases/observation-review/" + encodeURIComponent(householdId);
  const [target, setTarget] = useState<{ observation: Observation; action: ReturnAction } | null>(
    null,
  );
  const resultsRegion = useRef<HTMLElement>(null);
  const resultFeedback = useRef<HTMLDivElement>(null);
  const actionButton = useRef<HTMLButtonElement>(null);
  const focusResults = useRef(false);
  const submitting = useRef(false);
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

  async function returnToUnmatched() {
    if (submitting.current || !target) return;
    submitting.current = true;
    setSaving(true);
    setSaveError("");
    setNotice("");
    const { observation, action } = target;
    try {
      const response = await fetch(action.kind === "restore" ? endpoint + "/restore" : endpoint, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          observation_id: observation.observation_id,
          expected_version: observation.version,
          ...(action.kind === "unlink" ? action.target : {}),
        }),
      });
      if (response.status === 409 || response.status === 404) {
        // 表示中の版では変更できないため、一覧を取り直してから利用者に明細を選び直してもらう。
        await result.refetch();
        focusResults.current = true;
        setTarget(null);
        setSaveError("明細が更新されました。照合状態を確認して、もう一度選んでください。");
        return;
      }
      if (!response.ok) {
        setSaveError("未照合に戻せませんでした。もう一度お試しください。");
        return;
      }
      onReturnedToUnmatched();
      focusResults.current = true;
      setTarget(null);
      setNotice("未照合に戻しました。");
      await result.refetch();
    } catch {
      setSaveError("未照合に戻せませんでした。もう一度お試しください。");
    } finally {
      submitting.current = false;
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
      {observations.map((entry) => {
        const action = result.isError ? null : returnAction(view, entry);
        return (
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
              {action && (
                <button
                  type="button"
                  className="text-button"
                  disabled={saving}
                  onClick={(event) => {
                    actionButton.current = event.currentTarget;
                    focusResults.current = false;
                    setSaveError("");
                    setTarget({ observation: entry, action });
                  }}
                >
                  未照合に戻す
                </button>
              )}
            </div>
          </div>
        );
      })}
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
          if (!open && !submitting.current) setTarget(null);
        }}
        title="この明細を未照合に戻しますか？"
        description={
          view === "ignored"
            ? "除外した理由は履歴に残ります。"
            : target?.observation.linked_entity_kind === "transfer"
              ? "入出金の記録は残ります。"
              : "会計と添付ファイルは削除されません。"
        }
        confirmLabel="未照合に戻す"
        confirmDisabled={saving}
        cancelDisabled={saving}
        finalFocus={() =>
          focusResults.current || !actionButton.current?.isConnected
            ? (resultFeedback.current ?? resultsRegion.current)
            : actionButton.current
        }
        onConfirm={() => void returnToUnmatched()}
      >
        {saveError && <InlineError message={saveError} />}
      </ConfirmDialog>
    </section>
  );
}
