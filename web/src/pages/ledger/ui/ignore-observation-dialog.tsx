import { Dialog } from "@base-ui/react/dialog";
import { useQuery } from "@tanstack/react-query";
import { useRef, useState, type SubmitEvent } from "react";
import { z } from "zod";

import type { UnmatchedObservation } from "../../../shared/api";

import { errorMessage, formatTokyoDate, formatYen } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";

const targetSchema = z.object({
  observation_id: z.string(),
  version: z.string(),
  merchant: z.string(),
  amount_yen: z.number().nullable(),
  occurred_at: z.string().nullable(),
  occurred_on: z.string().nullable(),
});

function post(endpoint: string, input: object, signal?: AbortSignal) {
  return fetch(endpoint, {
    method: "POST",
    credentials: "include",
    signal,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
}

export function IgnoreObservationDialog({
  householdId,
  observation,
  onClose,
  onIgnored,
  onStateChanged,
}: {
  householdId: string;
  observation: UnmatchedObservation;
  onClose: () => void;
  onIgnored: () => void;
  onStateChanged: () => void;
}) {
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [conflict, setConflict] = useState(false);
  const saving = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);
  const endpoint = `/purchases/observation-review/${encodeURIComponent(householdId)}/ignore`;
  const target = useQuery({
    queryKey: [
      "ignore-observation",
      householdId,
      observation.documentId,
      observation.sourceReference,
    ],
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    queryFn: async ({ signal }) => {
      const response = await post(
        endpoint,
        {
          action: "preview",
          document_id: observation.documentId,
          source_reference: observation.sourceReference,
        },
        signal,
      );
      if (response.status === 409)
        throw new Error("照合状態が変わりました。一覧を更新してください。");
      if (!response.ok) throw new Error("明細を読み込めませんでした。");
      return targetSchema.parse(await response.json());
    },
  });
  const row = target.data;

  async function ignore(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!row || target.isFetching || target.isError || saving.current) return;
    const value = new FormData(event.currentTarget).get("reason");
    const reason = typeof value === "string" ? value.trim() : "";
    if (!reason) {
      setError("除外する理由を入力してください。");
      return;
    }
    if (new TextEncoder().encode(reason).length > 1_000) {
      setError("理由を短くしてください。");
      return;
    }
    setError("");
    saving.current = true;
    setPending(true);
    try {
      const result = await post(endpoint, {
        action: "apply",
        observation_id: row.observation_id,
        expected_version: row.version,
        reason,
      });
      if (result.status === 409 || result.status === 404) {
        setError("照合状態が変わりました。一覧を更新してからやり直してください。");
        setConflict(true);
        return;
      }
      if (result.status === 400) throw new Error("理由は改行なしで入力してください。");
      if (!result.ok) throw new Error("明細を除外できませんでした。");
      onIgnored();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
      saving.current = false;
    }
  }

  return (
    <Dialog.Root
      open
      disablePointerDismissal={pending}
      onOpenChange={(next) => {
        if (!next && !saving.current) {
          setError("");
          onClose();
        }
      }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              照合から除外
            </Dialog.Title>
          </div>
          <Dialog.Description className="confirm-dialog-description">
            明細は「除外済み」に残ります。
          </Dialog.Description>
          {target.isFetching && !row && <output>明細を読み込み中…</output>}
          {(error || target.isError) && (
            <InlineError message={error || errorMessage(target.error)} />
          )}
          {(target.isError || conflict) && (
            <div className="confirm-dialog-actions">
              <Dialog.Close type="button" className="button button-soft">
                閉じる
              </Dialog.Close>
              <button
                type="button"
                className="button button-primary"
                onClick={() => {
                  setError("");
                  onStateChanged();
                }}
              >
                一覧を更新
              </button>
            </div>
          )}
          {row && !target.isError && !conflict && (
            <form className="observation-ignore-form" onSubmit={ignore}>
              <div className="observation-ignore-summary">
                <div>
                  <b>{row.merchant || "店名なし"}</b>
                  <small>
                    {row.occurred_at ? formatTokyoDate(row.occurred_at) : row.occurred_on}
                  </small>
                </div>
                {row.amount_yen !== null && <b>{formatYen(row.amount_yen)}</b>}
              </div>
              <label>
                除外の理由
                <input name="reason" required maxLength={1000} readOnly={pending} />
              </label>
              <div className="confirm-dialog-actions">
                <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button
                  type="submit"
                  className="button button-primary"
                  disabled={pending || target.isFetching}
                >
                  {pending ? "除外中…" : "除外する"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
