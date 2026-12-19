import { useId, useRef, useState, useTransition } from "react";

import { MutationUserError, type Household, type Purchase } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui";
import { reviewPurchase, type ReviewPurchaseCommand } from "../api/review-purchase";

type Decision = "CONFIRM" | "REJECT";
type ReviewCommand = Omit<ReviewPurchaseCommand, "idempotencyKey" | "decision"> & {
  decision: Decision;
};
type ReviewConfirmation = {
  command: ReviewCommand;
  title: string;
  description: string;
};

type ReviewAttempt = {
  fingerprint: string;
  idempotencyKey: string;
};

export function PurchaseReviewActions({
  purchase,
  members,
  disabled,
  onReviewed,
  onDecisionSaved,
  refreshError,
  refreshing,
}: {
  purchase: Purchase;
  members: Household["members"];
  disabled: boolean;
  onReviewed: () => void | Promise<void>;
  onDecisionSaved: (decision: Decision) => void;
  refreshError: string;
  refreshing: boolean;
}) {
  const attempt = useRef<ReviewAttempt | null>(null);
  const busy = useRef(false);
  const feedback = useRef<HTMLOutputElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  const [confirmation, setConfirmation] = useState<ReviewConfirmation | null>(null);
  const [pending, setPending] = useState(false);
  const [refreshTransitionPending, startRefreshTransition] = useTransition();
  const [staleRevision, setStaleRevision] = useState<number | null>(null);
  const [message, setMessage] = useState("");
  const [reviewed, setReviewed] = useState<Decision | null>(null);
  const payer = purchase.payer;
  const [selectedPayer, setSelectedPayer] = useState<string | undefined>();
  const payerValue =
    selectedPayer ??
    (payer?.kind === "SHARED" ? "shared" : payer?.kind === "MEMBER" ? (payer.memberId ?? "") : "");
  const confirmPayer =
    payerValue === "shared"
      ? ({ kind: "SHARED" } as const)
      : members.some(({ id }) => id === payerValue)
        ? ({ kind: "MEMBER", memberId: payerValue } as const)
        : undefined;
  const unknownPayment =
    !payer && purchase.status === "DRAFT" && purchase.paymentAllocations.length === 0;
  const stale = staleRevision === purchase.revision;
  const actionsDisabled = disabled || pending || reviewed !== null || stale;
  const reloading = refreshing || refreshTransitionPending;
  const showReload = stale || (reviewed !== null && (reloading || Boolean(refreshError)));
  const payerHintId = useId();
  const needsPayer = Boolean(payer && !confirmPayer);
  const payerHint = needsPayer && !actionsDisabled ? "支払元を選ぶと確認済みにできます。" : "";
  const feedbackMessage = pending ? "保存中…" : message;

  const refresh = () => {
    startRefreshTransition(async () => {
      try {
        await onReviewed();
      } catch (error) {
        setMessage(errorMessage(error));
      }
    });
  };

  const submitDecision = async (command: ReviewCommand) => {
    if (busy.current || actionsDisabled) return;
    const { decision } = command;
    const fingerprint = JSON.stringify(command);
    if (attempt.current?.fingerprint !== fingerprint) {
      attempt.current = { fingerprint, idempotencyKey: crypto.randomUUID() };
    }
    busy.current = true;
    setPending(true);
    setMessage("");
    try {
      await reviewPurchase({ ...command, idempotencyKey: attempt.current.idempotencyKey });
      setReviewed(decision);
      onDecisionSaved(decision);
      refresh();
    } catch (error) {
      if (error instanceof MutationUserError && error.code === "CONFLICT") {
        setStaleRevision(purchase.revision);
        setMessage("会計を更新できませんでした。");
      } else {
        setMessage(errorMessage(error));
      }
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const requestDecision = (decision: Decision, trigger: HTMLButtonElement) => {
    const command = {
      purchaseId: purchase.id,
      expectedRevision: purchase.revision,
      decision,
      confirmUnknownPayment: decision === "CONFIRM" && unknownPayment,
      ...(decision === "CONFIRM" && payer && confirmPayer ? { payer: confirmPayer } : {}),
    } satisfies ReviewCommand;
    if (decision === "REJECT" || command.confirmUnknownPayment) {
      returnFocus.current = trigger;
      setConfirmation({
        command,
        title: decision === "REJECT" ? "会計を却下しますか？" : "支払いが未確認の会計",
        description:
          decision === "CONFIRM"
            ? "会計の内容だけを確認済みにします。支払い方法を登録するまで精算には反映されません。"
            : purchase.status === "POSTED"
              ? "元の仕訳を残したまま金額を取り消し、却下の履歴を残します。"
              : "支出には計上せず、却下の履歴を残します。",
      });
      return;
    }
    void submitDecision(command);
  };
  const confirmationChanged =
    confirmation !== null &&
    (confirmation.command.purchaseId !== purchase.id ||
      confirmation.command.expectedRevision !== purchase.revision);

  return (
    <section
      className="panel ledger-evidence-panel purchase-review-actions"
      aria-label="会計の確認"
    >
      {payer && reviewed === null && (
        <label>
          支払元
          <select
            value={payerValue}
            onChange={(event) => setSelectedPayer(event.currentTarget.value)}
            disabled={actionsDisabled}
          >
            <option value="">未確認</option>
            {members.map((member) => (
              <option key={member.id} value={member.id}>
                {member.displayName}
              </option>
            ))}
            <option value="shared">共用</option>
          </select>
        </label>
      )}
      <div className="purchase-review-buttons">
        <span aria-live="polite">
          {reviewed === "CONFIRM" ? "確認済み" : reviewed === "REJECT" ? "却下済み" : "未確認"}
        </span>
        <button
          className="button button-primary"
          type="button"
          aria-describedby={payerHint ? payerHintId : undefined}
          disabled={actionsDisabled || needsPayer}
          onClick={(event) => requestDecision("CONFIRM", event.currentTarget)}
        >
          確認済みにする
        </button>
        <button
          className="button button-soft"
          type="button"
          disabled={actionsDisabled}
          onClick={(event) => requestDecision("REJECT", event.currentTarget)}
        >
          却下
        </button>
      </div>
      {payerHint && <p id={payerHintId}>{payerHint}</p>}
      <output ref={feedback} tabIndex={-1} className="purchase-review-feedback">
        {feedbackMessage}
        {showReload && refreshError && <span>一覧を更新できませんでした。</span>}
      </output>
      {showReload && (
        <button
          className="text-button purchase-review-reload"
          type="button"
          disabled={reloading}
          onClick={() => {
            feedback.current?.focus({ preventScroll: true });
            refresh();
          }}
        >
          {reloading ? "読み込み中…" : "一覧を再読み込み"}
        </button>
      )}
      <ConfirmDialog
        open={confirmation !== null}
        onOpenChange={(open) => {
          if (!open) setConfirmation(null);
        }}
        title={confirmation?.title ?? ""}
        description={
          confirmation
            ? confirmationChanged
              ? "この会計が更新されました。最新の内容を確認してからもう一度操作してください。"
              : confirmation.description
            : ""
        }
        cancelLabel="戻る"
        confirmLabel={confirmation?.command.decision === "REJECT" ? "却下する" : "確認済みにする"}
        tone={confirmation?.command.decision === "REJECT" ? "danger" : "primary"}
        confirmDisabled={actionsDisabled || confirmationChanged}
        finalFocus={() => returnFocus.current}
        onConfirm={() => {
          if (!confirmation) return;
          returnFocus.current = feedback.current;
          setConfirmation(null);
          void submitDecision(confirmation.command);
        }}
      />
    </section>
  );
}
