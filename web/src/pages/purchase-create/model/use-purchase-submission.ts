import { useRef, useState, type SyntheticEvent } from "react";

import type { PaymentDraft } from "./purchase-payments";

import {
  makeIdempotencyKey,
  type Household,
  type PurchaseRecordingInput,
} from "../../../shared/api";
import {
  enqueuePurchase,
  errorMessage,
  parseTokyoDateTimeLocal,
  formatTokyoDate,
  MAX_YEN,
  type PurchaseDraftItem,
} from "../../../shared/lib";
import { convertPurchaseItems } from "./purchase-items";
import { positiveMemberWeights } from "./purchase-recording";

type SubmissionOverrides = {
  items: PurchaseDraftItem[];
  paymentAmount?: (payment: PaymentDraft) => number;
  paymentDifference?: number;
};

type SubmissionFieldError =
  | { field: "occurredAt" }
  | { field: "paymentAccount" | "paymentAmount"; paymentKey: string };

const invalidWeights = (weights: PurchaseRecordingInput["memberAllocations"]) =>
  Boolean(weights?.length && !positiveMemberWeights(weights));

export function usePurchaseSubmission({
  memberId,
  household,
  merchant,
  occurredAt,
  items,
  paymentRows,
  recording,
  paymentAutoTotal,
  paymentAmount,
  paymentDifference,
  prepareSubmission,
  onQueued,
  onSaved,
  idempotencyKey: sharedDraftId,
}: {
  memberId: string;
  household: Household;
  merchant: string;
  occurredAt: string;
  items: PurchaseDraftItem[];
  paymentRows: PaymentDraft[];
  recording: PurchaseRecordingInput | undefined;
  paymentAutoTotal: boolean;
  paymentAmount: (payment: PaymentDraft) => number;
  paymentDifference: number;
  prepareSubmission: () => Promise<Parameters<typeof enqueuePurchase>[2]>;
  onQueued: (idempotencyKey: string) => void;
  onSaved: (clearedDraftFingerprint: string | null | undefined) => void;
  idempotencyKey?: string;
}) {
  const [pending, setPending] = useState(false);
  const [message, setMessage] = useState("");
  const [fieldError, setFieldError] = useState<SubmissionFieldError | null>(null);
  const saving = useRef(false);

  const submit = async (event: SyntheticEvent, overrides?: SubmissionOverrides) => {
    event.preventDefault();
    if (saving.current) return;
    const submittedItems = overrides?.items ?? items;
    const submittedPaymentAmount = overrides?.paymentAmount ?? paymentAmount;
    const submittedPaymentDifference = overrides?.paymentDifference ?? paymentDifference;
    setFieldError(null);
    if (!memberId.trim()) {
      setMessage("ログイン中のメンバーを確認できません");
      return;
    }
    if (!submittedItems.length) {
      setMessage("品目を1つ以上追加してください");
      return;
    }
    const dateOnly = !occurredAt.includes("T");
    const occurredAtIso = parseTokyoDateTimeLocal(dateOnly ? `${occurredAt}T00:00` : occurredAt);
    if (!occurredAtIso || (dateOnly && formatTokyoDate(occurredAtIso) !== occurredAt)) {
      setFieldError({ field: "occurredAt" });
      setMessage("");
      return;
    }
    if (
      Math.abs(submittedItems.reduce((total, item) => total + Number(item.amount), 0)) > MAX_YEN
    ) {
      setMessage("会計の合計金額が上限を超えています");
      return;
    }
    if (recording) {
      if (invalidWeights(recording.memberAllocations)) {
        setMessage("会計の負担割合を1人以上に設定してください");
        return;
      }
      const invalidItem = submittedItems.find((item) => invalidWeights(item.memberAllocations));
      if (invalidItem) {
        setMessage(`${invalidItem.name}の負担割合を1人以上に設定してください`);
        return;
      }
    } else {
      if (submittedItems.some((item) => Number(item.amount) < 0)) {
        setMessage("マイナスの品目は新しい買い物で記録してください");
        return;
      }
      if (!household.accounts.length) {
        setMessage("支払い方法を登録してください");
        return;
      }
      const missingPaymentAccount = paymentRows.find(
        (payment) => !household.accounts.some((account) => account.id === payment.paymentAccountId),
      );
      if (missingPaymentAccount) {
        setFieldError({ field: "paymentAccount", paymentKey: missingPaymentAccount.key });
        setMessage("");
        return;
      }
      const autoRemainderKey = paymentAutoTotal ? paymentRows.at(-1)?.key : undefined;
      const invalidPaymentAmount = paymentRows.find(
        (payment) => payment.key !== autoRemainderKey && submittedPaymentAmount(payment) < 1,
      );
      if (invalidPaymentAmount) {
        setFieldError({ field: "paymentAmount", paymentKey: invalidPaymentAmount.key });
        setMessage("");
        return;
      }
      const lastPayment = paymentRows[paymentRows.length - 1];
      const firstPayment = paymentRows[0];
      if (
        autoRemainderKey &&
        paymentRows.length > 1 &&
        lastPayment &&
        firstPayment &&
        submittedPaymentAmount(lastPayment) < 1
      ) {
        setFieldError({ field: "paymentAmount", paymentKey: firstPayment.key });
        setMessage("");
        return;
      }
      if (submittedPaymentDifference !== 0) {
        const editablePayments = paymentRows.filter((payment) => payment.key !== autoRemainderKey);
        if (editablePayments.length === 1 && editablePayments[0]) {
          setFieldError({ field: "paymentAmount", paymentKey: editablePayments[0].key });
          setMessage("");
          return;
        }
        setMessage("支払い方法と金額を確認してください");
        return;
      }
      if (!paymentRows.length) {
        setMessage("支払い方法と金額を確認してください");
        return;
      }
    }

    saving.current = true;
    setPending(true);
    setMessage("");
    try {
      const draftOptions = await prepareSubmission();
      const idempotencyKey = sharedDraftId ?? makeIdempotencyKey();
      const clearedDraftFingerprint = await enqueuePurchase(
        {
          idempotencyKey,
          householdId: household.id,
          occurredAt: occurredAtIso,
          datePrecision: dateOnly ? "DATE_ONLY" : "DATE_TIME",
          merchant: merchant.trim(),
          origin: "MANUAL",
          ...(recording
            ? {
                recording: {
                  ...recording,
                  payer: recording.payer ?? { kind: "UNKNOWN" },
                  paymentIdentifier: recording.paymentIdentifier?.trim() || undefined,
                  memberAllocations: positiveMemberWeights(recording.memberAllocations),
                },
              }
            : {
                paymentAllocations: paymentRows.map((payment) => ({
                  paymentAccountId: payment.paymentAccountId,
                  amountYen: submittedPaymentAmount(payment),
                })),
              }),
          items: convertPurchaseItems(submittedItems, Boolean(recording)),
        },
        memberId,
        draftOptions,
      );
      onSaved(clearedDraftFingerprint);
      onQueued(idempotencyKey);
    } catch (reason) {
      setMessage(errorMessage(reason));
    } finally {
      saving.current = false;
      setPending(false);
    }
  };

  const clearFieldError = (field: SubmissionFieldError["field"], paymentKey?: string) => {
    setFieldError((current) =>
      current?.field === field &&
      (current.field === "occurredAt" || current.paymentKey === paymentKey)
        ? null
        : current,
    );
  };

  return { pending, message, setMessage, fieldError, clearFieldError, submit };
}
