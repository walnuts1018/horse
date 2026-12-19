import { useRef, useState, type FormEvent } from "react";

import { makeIdempotencyKey, type Household, type Purchase } from "../../../shared/api";
import { errorMessage, formatYen, MAX_YEN } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  correctRecordedPurchase,
  type CorrectRecordedPurchaseInput,
} from "../api/correct-recorded-purchase";

export function CorrectRecordedPurchaseForm({
  household,
  purchase,
  onDirty,
  onCancel,
  onSaved,
}: {
  household: Household;
  purchase: Purchase;
  onDirty: () => void;
  onCancel: () => void;
  onSaved: () => Promise<void> | void;
}) {
  const [expectedRevision] = useState(purchase.revision);
  const [original] = useState(
    purchase.totalYen +
      (purchase.recordedAdjustments ?? []).reduce(
        (sum, adjustment) => sum + adjustment.amountDeltaYen,
        0,
      ),
  );
  const [amount, setAmount] = useState(String(original));
  const [payer, setPayer] = useState("");
  const [weights, setWeights] = useState<Record<string, string>>({});
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState(false);
  const [confirmation, setConfirmation] = useState<Omit<
    CorrectRecordedPurchaseInput,
    "idempotencyKey"
  > | null>(null);
  const [error, setError] = useState("");
  const attempt = useRef<{ payload: string; key: string }>(null);
  const busy = useRef(false);

  const review = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    if (!reason.trim()) {
      setError("訂正理由を入力してください。");
      return;
    }
    setConfirmation({
      householdId: household.id,
      purchaseId: purchase.id,
      expectedRevision,
      replacementTotalYen: Number(amount),
      reason: reason.trim(),
      payer:
        payer === "shared"
          ? { kind: "SHARED" }
          : payer
            ? { kind: "MEMBER", memberId: payer }
            : undefined,
      memberAllocations: Object.entries(weights).flatMap(([memberId, raw]) => {
        const weight = Number(raw);
        return weight > 0 ? [{ memberId, weight }] : [];
      }),
    });
  };
  const save = async () => {
    if (!confirmation || busy.current) return;
    const input = confirmation;
    const payload = JSON.stringify(input);
    if (attempt.current?.payload !== payload)
      attempt.current = { payload, key: makeIdempotencyKey() };
    busy.current = true;
    setPending(true);
    setConfirmation(null);
    try {
      await correctRecordedPurchase({ ...input, idempotencyKey: attempt.current.key });
      await onSaved();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  return (
    <form className="panel ledger-evidence-panel" onSubmit={review} onInput={onDirty}>
      <h3>会計の訂正</h3>
      <div className="purchase-review-buttons">
        <label>
          訂正後の合計
          <input
            required
            value={amount}
            type="number"
            min={-MAX_YEN}
            max={MAX_YEN}
            step={1}
            inputMode="numeric"
            onChange={(event) => setAmount(event.currentTarget.value)}
          />
        </label>
        <button
          type="button"
          className="button button-soft"
          aria-label="合計の正負を切り替える"
          onClick={() => {
            onDirty();
            setAmount((value) => (value.startsWith("-") ? value.slice(1) : `-${value || "0"}`));
          }}
        >
          ±
        </button>
        <label>
          支払元
          <select value={payer} onChange={(event) => setPayer(event.currentTarget.value)}>
            <option value="">変更しない</option>
            {household.members.map((member) => (
              <option key={member.id} value={member.id}>
                {member.displayName}
              </option>
            ))}
            <option value="shared">共用</option>
          </select>
        </label>
      </div>
      <details>
        <summary>負担割合の変更</summary>
        {household.members.map((member) => (
          <label key={member.id}>
            {member.displayName}
            <input
              type="number"
              inputMode="numeric"
              min={0}
              max={2_147_483_647}
              step={1}
              value={weights[member.id] ?? ""}
              onChange={(event) => {
                const value = event.currentTarget.value;
                setWeights((current) => ({ ...current, [member.id]: value }));
              }}
            />
          </label>
        ))}
      </details>
      <label>
        訂正理由
        <input
          required
          maxLength={500}
          value={reason}
          onChange={(event) => setReason(event.currentTarget.value)}
        />
      </label>
      {error && <InlineError message={error} />}
      <div className="purchase-review-buttons">
        <button className="button button-soft" type="button" disabled={pending} onClick={onCancel}>
          キャンセル
        </button>
        <button
          className="button button-primary"
          type="submit"
          disabled={
            pending ||
            purchase.revision !== expectedRevision ||
            (Number(amount) === original &&
              original !== 0 &&
              !payer &&
              !Object.values(weights).some((value) => Number(value) > 0))
          }
        >
          確認
        </button>
      </div>
      <ConfirmDialog
        open={confirmation !== null}
        onOpenChange={(open) => {
          if (!open) setConfirmation(null);
        }}
        title={
          confirmation?.replacementTotalYen === 0
            ? "会計を取り消しますか？"
            : "会計を訂正しますか？"
        }
        description={`${formatYen(original)} → ${formatYen(confirmation?.replacementTotalYen ?? original)}。差額は今月の精算に反映されます。`}
        confirmLabel={confirmation?.replacementTotalYen === 0 ? "会計を取り消す" : "訂正する"}
        onConfirm={save}
      />
    </form>
  );
}
