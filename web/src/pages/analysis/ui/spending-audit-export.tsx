import { Dialog } from "@base-ui/react/dialog";
import { Download, X } from "lucide-react";
import { useId, useRef, useState, type SubmitEvent } from "react";

import { errorMessage, isRecord } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";

export function SpendingAuditExport({
  householdId,
  month,
  includePending,
}: {
  householdId: string;
  month: string;
  includePending: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [invalidDates, setInvalidDates] = useState(false);
  const errorId = useId();
  const busy = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const from = `${month}-01`;
  const monthEnd = new Date(`${from}T00:00:00Z`);
  monthEnd.setUTCMonth(monthEnd.getUTCMonth() + 1, 0);
  const through = monthEnd.toISOString().slice(0, 10);

  async function download(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy.current) return;
    const values = new FormData(event.currentTarget);
    const readDate = (field: "from" | "through") => {
      const value = values.get(field);
      return typeof value === "string" ? value : "";
    };
    const dates = { from: readDate("from"), through: readDate("through") };
    if (dates.from > dates.through) {
      setInvalidDates(true);
      setError("終了日は開始日以降にしてください。");
      const throughInput = event.currentTarget.elements.namedItem("through");
      if (throughInput instanceof HTMLInputElement) throughInput.focus();
      return;
    }
    const search = new URLSearchParams({
      ...dates,
      include_pending: String(values.has("includePending")),
    });
    busy.current = true;
    setPending(true);
    setError("");
    try {
      const response = await fetch(
        `/exports/purchase-audit/${encodeURIComponent(householdId)}?${search}`,
        { credentials: "include" },
      );
      if (!response.ok) {
        const body: unknown =
          response.status === 400 ? await response.json().catch(() => null) : null;
        throw new Error(
          isRecord(body) && typeof body.message === "string"
            ? body.message
            : "集計を書き出せませんでした。",
        );
      }
      if (!response.headers.get("Content-Type")?.startsWith("application/json")) {
        throw new Error("集計を書き出せませんでした。");
      }
      const url = URL.createObjectURL(await response.blob());
      const link = document.createElement("a");
      link.href = url;
      link.download = `horse-集計-${dates.from}_${dates.through}.json`;
      document.body.append(link);
      try {
        link.click();
      } finally {
        link.remove();
        // ダウンロードの開始前にURLが無効にならないよう、解放を遅らせる。
        window.setTimeout(() => URL.revokeObjectURL(url), 10_000);
      }
      setOpen(false);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending}
      onOpenChange={(next) => {
        if (busy.current) return;
        setOpen(next);
        setInvalidDates(false);
        setError("");
      }}
    >
      <Dialog.Trigger ref={trigger} type="button" className="text-button spending-export-trigger">
        <Download size={16} aria-hidden="true" /> 集計を書き出す
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" finalFocus={trigger}>
          <div className="dialog-header">
            <Dialog.Title>集計を書き出す</Dialog.Title>
            <Dialog.Close
              type="button"
              className="icon-button"
              aria-label="閉じる"
              disabled={pending}
            >
              <X size={18} aria-hidden="true" />
            </Dialog.Close>
          </div>
          {open && (
            <form
              className="spending-audit-form"
              onSubmit={download}
              onChange={(event) => {
                if (
                  invalidDates &&
                  event.target instanceof HTMLInputElement &&
                  event.target.type === "date"
                ) {
                  setInvalidDates(false);
                  setError("");
                }
              }}
            >
              <label>
                開始日
                <input type="date" name="from" defaultValue={from} required readOnly={pending} />
              </label>
              <label>
                終了日
                <input
                  type="date"
                  name="through"
                  defaultValue={through}
                  aria-invalid={invalidDates || undefined}
                  aria-describedby={invalidDates ? errorId : undefined}
                  required
                  readOnly={pending}
                />
              </label>
              <label className="spending-audit-scope">
                <input
                  type="checkbox"
                  name="includePending"
                  defaultChecked={includePending}
                  disabled={pending}
                />
                未確認の会計を含む
              </label>
              {error && (
                <div id={errorId}>
                  <InlineError message={error} />
                </div>
              )}
              <div className="confirm-dialog-actions">
                <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button className="button button-primary" type="submit" disabled={pending}>
                  {pending ? "書き出し中…" : "JSONを書き出す"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
