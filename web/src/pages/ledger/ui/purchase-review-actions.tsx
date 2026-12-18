import { startTransition, useRef, useState } from "react";

import { MutationUserError, type Purchase } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { reviewPurchase, type ReviewPurchaseCommand } from "../api/review-purchase";

type Decision = "CONFIRM" | "REJECT";

type ReviewAttempt = {
  fingerprint: string;
  idempotencyKey: string;
};

export function PurchaseReviewActions({
  purchase,
  disabled,
  onReviewed,
}: {
  purchase: Purchase;
  disabled: boolean;
  onReviewed: () => void | Promise<void>;
}) {
  const attempt = useRef<ReviewAttempt | null>(null);
  const busy = useRef(false);
  const [pending, setPending] = useState(false);
  const [staleRevision, setStaleRevision] = useState<number | null>(null);
  const [message, setMessage] = useState("");
  const [reviewed, setReviewed] = useState(false);
  const unknownPayment = purchase.status === "DRAFT" && purchase.paymentAllocations.length === 0;
  const stale = staleRevision === purchase.revision;
  const actionsDisabled = disabled || pending || reviewed || stale;

  const refresh = () => {
    startTransition(async () => {
      try {
        await onReviewed();
      } catch (error) {
        setMessage(errorMessage(error));
      }
    });
  };

  const decide = async (decision: Decision) => {
    if (busy.current || actionsDisabled) return;
    const confirmUnknownPayment = decision === "CONFIRM" && unknownPayment;
    if (
      confirmUnknownPayment &&
      !window.confirm(
        "支払い方法が未設定です。精算には反映せず、会計の内容だけを確認済みにしますか？",
      )
    ) {
      return;
    }
    if (decision === "REJECT") {
      const explanation =
        purchase.status === "POSTED"
          ? "この会計を却下しますか？逆仕訳で記録済みの金額を取り消し、却下履歴を残します。"
          : "この会計を却下しますか？支出には記録せず、却下履歴を残します。";
      if (!window.confirm(explanation)) return;
    }
    const command = {
      purchaseId: purchase.id,
      expectedRevision: purchase.revision,
      decision,
      confirmUnknownPayment,
    } satisfies Omit<ReviewPurchaseCommand, "idempotencyKey">;
    const fingerprint = JSON.stringify(command);
    if (attempt.current?.fingerprint !== fingerprint) {
      attempt.current = { fingerprint, idempotencyKey: crypto.randomUUID() };
    }
    busy.current = true;
    setPending(true);
    setMessage("");
    try {
      await reviewPurchase({ ...command, idempotencyKey: attempt.current.idempotencyKey });
      setReviewed(true);
      setMessage(decision === "CONFIRM" ? "確認済みにしました。" : "却下しました。");
      refresh();
    } catch (error) {
      if (error instanceof MutationUserError && error.code === "CONFLICT") {
        setStaleRevision(purchase.revision);
        setMessage("会計を変更できませんでした。最新の内容を読み込み、確認してください。");
      } else {
        setMessage(errorMessage(error));
      }
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  return (
    <section
      className="panel ledger-evidence-panel purchase-review-actions"
      aria-label="会計の確認"
    >
      <div className="purchase-review-buttons">
        <span>未確認</span>
        <button
          className="button button-primary"
          type="button"
          disabled={actionsDisabled}
          onClick={() => void decide("CONFIRM")}
        >
          確認済みにする
        </button>
        <button
          className="button button-soft"
          type="button"
          disabled={actionsDisabled}
          onClick={() => void decide("REJECT")}
        >
          却下
        </button>
      </div>
      <output className="purchase-review-feedback">
        {pending ? "保存中…" : message || (unknownPayment ? "支払い方法は未設定です。" : "")}
      </output>
      {stale && (
        <button className="text-button purchase-review-reload" type="button" onClick={refresh}>
          最新の内容を読み込む
        </button>
      )}
    </section>
  );
}
