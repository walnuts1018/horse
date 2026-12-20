import { Clock3 } from "lucide-react";
import { useRef, useState } from "react";

import type { Purchase } from "../../../shared/api";

import {
  applyCorrectionProposals,
  CORRECTION_BATCH_LIMIT,
  draftTimeCorrections,
  previewCorrectionProposals,
  type CorrectionPreview,
  type DraftTimeCorrection,
} from "../../../entities/purchase";
import {
  errorMessage,
  formatTokyoDate,
  formatTokyoDateTimeLocal,
  formatYen,
  parseTokyoDateTimeLocal,
} from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import { purchaseSelectionAction } from "../model/ledger-selection-mode";

function timeInput(iso: string): string {
  const hourMinute = formatTokyoDateTimeLocal(iso).slice(11);
  const seconds = new Date(iso).getUTCSeconds().toString().padStart(2, "0");
  return hourMinute ? `${hourMinute}:${seconds}` : "";
}

function recordedTime(purchase: Purchase) {
  return purchase.datePrecision === "DATE_ONLY" ? "" : timeInput(purchase.occurredAt);
}

export function PurchaseBulkTimeAction({
  householdId,
  selected,
  onApplied,
}: {
  householdId: string;
  selected: Purchase[];
  onApplied: (count: number) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const performing = useRef(false);
  const requestKey = useRef<{ body: string; id: string } | null>(null);
  const [open, setOpen] = useState(false);
  const [snapshot, setSnapshot] = useState<Purchase[]>([]);
  const [times, setTimes] = useState<Record<string, string>>({});
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [prepared, setPrepared] = useState<{
    ids: string[];
    originalByProposal: Record<string, string>;
    impact: CorrectionPreview;
  } | null>(null);

  const selectionChanged =
    selected.length !== snapshot.length ||
    snapshot.some(
      (row) => !selected.some(({ id, revision }) => id === row.id && revision === row.revision),
    );
  const unavailable =
    selected.length === 0 || selected.some((row) => purchaseSelectionAction(row) !== "merge");
  const changed: DraftTimeCorrection[] = snapshot.flatMap((row) => {
    const value = times[row.id];
    if (!value) return [];
    const time = value.length === 5 ? `${value}:00` : value;
    const date = formatTokyoDate(row.occurredAt);
    const updated = parseTokyoDateTimeLocal(`${date}T${time}`);
    return updated && time !== recordedTime(row)
      ? [{ purchaseId: row.id, expectedRevision: row.revision, occurredAt: updated }]
      : [];
  });
  const blocked = selectionChanged
    ? "選択した会計が変わりました。閉じて選び直してください。"
    : snapshot.length > CORRECTION_BATCH_LIMIT
      ? `1回に訂正できるのは${CORRECTION_BATCH_LIMIT}件までです。`
      : "";

  const start = () => {
    requestKey.current = null;
    setSnapshot(selected);
    setTimes(Object.fromEntries(selected.map((row) => [row.id, recordedTime(row)])));
    setReason("");
    setError("");
    setPrepared(null);
    setOpen(true);
  };

  async function confirm() {
    if (performing.current || blocked || unavailable) return;
    performing.current = true;
    setPending(true);
    setError("");
    try {
      if (prepared?.impact.preview_id) {
        const result = await applyCorrectionProposals(
          householdId,
          prepared.ids,
          prepared.impact.preview_id,
        );
        setOpen(false);
        onApplied(result.changes.length);
      } else {
        const body = { householdId, reason: reason.trim(), corrections: changed };
        const key = JSON.stringify(body);
        if (requestKey.current?.body !== key) {
          requestKey.current = { body: key, id: crypto.randomUUID() };
        }
        const result = await draftTimeCorrections({
          ...body,
          idempotencyKey: requestKey.current.id,
        });
        const ids = result.map((proposal) => proposal.proposal_id);
        const impact = await previewCorrectionProposals(householdId, ids);
        if (!impact.preview_id || impact.conflicts.length) {
          setError("訂正できない会計があります。選択した会計と時刻を確認してください。");
          return;
        }
        setPrepared({
          ids,
          originalByProposal: Object.fromEntries(
            result.map((proposal) => [proposal.proposal_id, proposal.purchase_id]),
          ),
          impact,
        });
      }
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      performing.current = false;
      setPending(false);
    }
  }

  if (unavailable && !open) return null;
  return (
    <>
      {!unavailable && (
        <button ref={trigger} type="button" className="button button-soft" onClick={start}>
          <Clock3 size={16} aria-hidden="true" /> 時刻をまとめて訂正
        </button>
      )}
      <ConfirmDialog
        open={open}
        onOpenChange={(next) => {
          if (!performing.current) setOpen(next);
        }}
        title="時刻をまとめて訂正"
        description={
          prepared
            ? `${prepared.ids.length}件の時刻を訂正します。金額と精算額は変わりません。`
            : "会計日は変えず、変更する時刻を入力してください。"
        }
        confirmLabel={pending ? "確認中…" : prepared ? "訂正する" : "変更内容を確認"}
        confirmDisabled={
          pending ||
          unavailable ||
          Boolean(blocked) ||
          (!prepared && (!changed.length || !reason.trim()))
        }
        cancelDisabled={pending}
        finalFocus={() => trigger.current}
        onConfirm={() => void confirm()}
      >
        {prepared ? (
          <>
            <ul className="bulk-time-list">
              {prepared.impact.changes.map((change) => {
                const originalId = prepared.originalByProposal[change.proposal_ids[0] ?? ""];
                const original = snapshot.find(({ id }) => id === originalId);
                return (
                  <li key={change.purchase_id}>
                    <strong>{change.merchant || "店舗不明"}</strong>
                    <span>
                      {formatTokyoDate(change.before_occurred_at)} ·{" "}
                      {original?.datePrecision === "DATE_ONLY"
                        ? "時刻なし"
                        : timeInput(change.before_occurred_at)}
                      {" → "}
                      {timeInput(change.after_occurred_at)}
                    </span>
                  </li>
                );
              })}
            </ul>
            <button
              type="button"
              className="text-button"
              disabled={pending}
              onClick={() => {
                setPrepared(null);
                setError("");
              }}
            >
              時刻を入力し直す
            </button>
          </>
        ) : (
          <div className="bulk-time-fields">
            <ol className="bulk-time-list">
              {snapshot.map((row, index) => (
                <li key={row.id}>
                  <label>
                    <strong>
                      {index + 1}. {row.merchant || "店舗不明"}
                    </strong>
                    <small>
                      {formatTokyoDate(row.occurredAt)} · {formatYen(row.totalYen)}
                    </small>
                    <input
                      type="time"
                      step={1}
                      value={times[row.id] ?? ""}
                      disabled={pending}
                      onChange={(event) => {
                        const time = event.target.value;
                        setTimes((old) => ({ ...old, [row.id]: time }));
                      }}
                    />
                  </label>
                </li>
              ))}
            </ol>
            <label>
              訂正の理由
              <input
                value={reason}
                maxLength={500}
                readOnly={pending}
                onChange={(event) => setReason(event.target.value)}
              />
            </label>
          </div>
        )}
        {(blocked || error) && <InlineError message={blocked || error} />}
      </ConfirmDialog>
    </>
  );
}
