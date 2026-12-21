import { useRef, useState } from "react";

import {
  applyCorrectionProposals,
  previewCorrectionProposals,
  type CorrectionPreview,
} from "../../../entities/purchase";
import { makeIdempotencyKey, type Purchase } from "../../../shared/api";
import { errorMessage, formatYen } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import { createCorrectionDraft } from "../api/correct-recorded-purchase";
import { reviewPurchase } from "../api/review-purchase";

type Confirmation =
  | { kind: "draft"; revision: number }
  | { kind: "recorded"; revision: number; preview: CorrectionPreview; proposalId: string };

function balance(yen: number) {
  if (yen === 0) return "差額なし";
  return `${formatYen(Math.abs(yen))}を${yen > 0 ? "受け取る" : "支払う"}`;
}

function SettlementImpact({ preview }: { preview: CorrectionPreview }) {
  const members = new Map(
    [...preview.settlement_before, ...preview.settlement_after].map((row) => [
      row.member_id,
      row.display_name,
    ]),
  );
  const before = new Map(preview.settlement_before.map((row) => [row.member_id, row.amount_yen]));
  const after = new Map(preview.settlement_after.map((row) => [row.member_id, row.amount_yen]));
  const changed = [...members].flatMap(([id, name]) => {
    const from = before.get(id) ?? 0;
    const to = after.get(id) ?? 0;
    return from === to ? [] : [{ id, name, from, to }];
  });
  const sharedBefore = preview.shared_before_yen ?? 0;
  const sharedAfter = preview.shared_after_yen ?? 0;
  if (changed.length === 0 && sharedBefore === sharedAfter) return <p>精算額は変わりません。</p>;
  return (
    <dl>
      {changed.map(({ id, name, from, to }) => (
        <div key={id}>
          <dt>{name}</dt>
          <dd>
            {balance(from)} → {balance(to)}
          </dd>
        </div>
      ))}
      {sharedBefore !== sharedAfter && (
        <div>
          <dt>共用口座の記録上の残り</dt>
          <dd>
            {formatYen(sharedBefore)} → {formatYen(sharedAfter)}
          </dd>
        </div>
      )}
    </dl>
  );
}

export function PurchaseRemovalAction({
  householdId,
  purchase,
  disabled,
  onRemoved,
}: {
  householdId: string;
  purchase: Purchase;
  disabled: boolean;
  onRemoved: (revision?: number) => void;
}) {
  const draft = purchase.status === "DRAFT" && purchase.reviewStatus === "PENDING";
  const recorded = purchase.status === "POSTED" && purchase.reviewStatus === "CONFIRMED";
  const [confirmation, setConfirmation] = useState<Confirmation | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const busy = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const attempt = useRef<{ revision: number; key: string; proposalId?: string }>(null);
  if (!draft && !recorded) return null;

  const label = draft ? "会計を削除" : "会計を取り消す";
  const open = async () => {
    if (busy.current || disabled) return;
    setError("");
    if (draft) {
      setConfirmation({ kind: "draft", revision: purchase.revision });
      return;
    }
    busy.current = true;
    setPending(true);
    try {
      if (attempt.current?.revision !== purchase.revision) {
        attempt.current = { revision: purchase.revision, key: makeIdempotencyKey() };
      }
      const work = attempt.current;
      if (!work.proposalId) {
        const result = await createCorrectionDraft(purchase.id, {
          expectedRevision: work.revision,
          idempotencyKey: work.key,
          reason: "会計の取消",
          patch: { cancel: true },
        });
        work.proposalId = result.proposalId;
      }
      const preview = await previewCorrectionProposals(householdId, [work.proposalId]);
      if (!preview.preview_id || preview.conflicts.length || preview.changes.length !== 1) {
        throw new Error("会計が更新されたか、取り消せない記録です。開き直して確認してください。");
      }
      setConfirmation({
        kind: "recorded",
        revision: work.revision,
        preview,
        proposalId: work.proposalId,
      });
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const submit = async () => {
    if (!confirmation || confirmation.revision !== purchase.revision || busy.current || disabled)
      return;
    busy.current = true;
    setPending(true);
    setError("");
    try {
      if (confirmation.kind === "draft") {
        if (attempt.current?.revision !== confirmation.revision) {
          attempt.current = { revision: confirmation.revision, key: makeIdempotencyKey() };
        }
        await reviewPurchase({
          purchaseId: purchase.id,
          expectedRevision: confirmation.revision,
          decision: "DELETE",
          idempotencyKey: attempt.current.key,
        });
        onRemoved(confirmation.revision + 1);
      } else {
        const id = confirmation.preview.preview_id;
        if (!id) return;
        await applyCorrectionProposals(householdId, [confirmation.proposalId], id);
        onRemoved();
      }
      setConfirmation(null);
    } catch (cause) {
      setConfirmation(null);
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const changed = confirmation !== null && confirmation.revision !== purchase.revision;
  const amount =
    confirmation?.kind === "recorded" ? confirmation.preview.changes[0]?.before_yen : undefined;
  return (
    <div className="ledger-detail-removal">
      <button
        type="button"
        className="text-button"
        disabled={disabled || pending}
        ref={trigger}
        onClick={() => void open()}
      >
        {pending ? "処理中…" : label}
      </button>
      {error && <InlineError message={error} />}
      <ConfirmDialog
        open={confirmation !== null}
        onOpenChange={(visible) => {
          if (!visible && !busy.current) setConfirmation(null);
        }}
        title={draft ? "未確認の会計を削除しますか？" : "確定済みの会計を取り消しますか？"}
        description={
          changed
            ? "会計が更新されました。閉じてから最新の内容を確認してください。"
            : draft
              ? "削除後も元に戻せます。"
              : `${purchase.merchant || "店名未登録"}${amount === undefined ? "" : `・${formatYen(amount)}`}を帳簿と精算から除きます。明細と資料は記録に残ります。`
        }
        confirmLabel={draft ? "削除する" : "取り消す"}
        cancelLabel="戻る"
        tone="danger"
        confirmDisabled={disabled || pending || changed}
        cancelDisabled={pending}
        finalFocus={() => trigger.current}
        onConfirm={() => void submit()}
      >
        {!changed && confirmation?.kind === "recorded" && (
          <SettlementImpact preview={confirmation.preview} />
        )}
      </ConfirmDialog>
    </div>
  );
}
