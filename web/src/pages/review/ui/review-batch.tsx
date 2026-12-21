import { useRef, useState } from "react";

import type { Household, Purchase } from "../../../shared/api";

import { MutationUserError } from "../../../shared/api";
import { errorMessage, formatYen } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import { confirmPurchaseBatch, type BatchInput } from "../api/review-batch";
import { canConfirmPurchase } from "../model/review-queue";

type Preview = Awaited<ReturnType<typeof confirmPurchaseBatch>>;
type Attempt = { rows: Purchase[]; input: BatchInput; impact: Preview };

export function ReviewBatch({
  household,
  purchases,
  disabled,
  onApplied,
  onConflict,
}: {
  household: Household;
  purchases: readonly Purchase[];
  disabled: boolean;
  onApplied: (rows: Purchase[]) => void;
  onConflict: () => void;
}) {
  const [selected, setSelected] = useState<Attempt>();
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");
  const busy = useRef(false);
  const eligible = purchases
    .filter(
      (purchase) => purchase.status === "DRAFT" && purchase.payer && canConfirmPurchase(purchase),
    )
    .slice(0, 100);
  const stale = selected?.rows.some(
    (row) => !purchases.some(({ id, revision }) => id === row.id && revision === row.revision),
  );
  async function request() {
    if (disabled || busy.current || eligible.length < 2) return;
    setError("");
    busy.current = true;
    setSubmitting(true);
    try {
      const input = {
        householdId: household.id,
        requestId: crypto.randomUUID(),
        purchases: eligible.map(({ id, revision }) => ({
          purchaseId: id,
          expectedRevision: revision,
        })),
      } satisfies BatchInput;
      const impact = await confirmPurchaseBatch(input);
      setSelected({ rows: eligible, input, impact });
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      busy.current = false;
      setSubmitting(false);
    }
  }
  async function apply() {
    if (!selected || disabled || stale || busy.current) return;
    busy.current = true;
    setSubmitting(true);
    setError("");
    try {
      await confirmPurchaseBatch({ ...selected.input, expected: selected.impact });
      setSelected(undefined);
      onApplied(selected.rows);
    } catch (reason) {
      if (reason instanceof MutationUserError && reason.code === "CONFLICT") {
        setSelected(undefined);
        onConflict();
      }
      setError(errorMessage(reason));
    } finally {
      busy.current = false;
      setSubmitting(false);
    }
  }
  if (!selected && eligible.length < 2 && !error) return null;
  const impact = selected?.impact;
  return (
    <div className="review-batch">
      <button
        className="text-button review-secondary-action"
        type="button"
        disabled={submitting || disabled || eligible.length < 2}
        onClick={() => void request()}
      >
        {submitting && !selected ? "計算中…" : `${eligible.length}件を一括確定`}
      </button>
      {error && !selected && <InlineError message={error} />}
      <ConfirmDialog
        open={Boolean(selected)}
        onOpenChange={(open) => {
          if (!open && !submitting) setSelected(undefined);
        }}
        title={`${impact?.count ?? 0}件を確定`}
        description={
          stale
            ? "取引が変更されました。閉じてから、一括確定をやり直してください。"
            : impact
              ? `合計 ${formatYen(impact.totalYen)}`
              : ""
        }
        confirmLabel={submitting ? "保存中…" : "確定する"}
        cancelLabel="キャンセル"
        confirmDisabled={Boolean(stale) || disabled || submitting || !impact}
        cancelDisabled={submitting}
        onConfirm={() => void apply()}
      >
        {error && <InlineError message={error} />}
        {impact && (
          <>
            <h3>精算額の変化</h3>
            <dl>
              {impact.lines.map(({ memberId, beforeYen, afterYen }) => (
                <div key={memberId}>
                  <dt>
                    {household.members.find(({ id }) => id === memberId)?.displayName ?? "退会済み"}
                  </dt>
                  <dd>
                    {formatYen(beforeYen)} → {formatYen(afterYen)}
                  </dd>
                </div>
              ))}
              {impact.sharedBeforeYen !== impact.sharedAfterYen && (
                <div>
                  <dt>共用</dt>
                  <dd>
                    {formatYen(impact.sharedBeforeYen)} → {formatYen(impact.sharedAfterYen)}
                  </dd>
                </div>
              )}
            </dl>
          </>
        )}
      </ConfirmDialog>
    </div>
  );
}
