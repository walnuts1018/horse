import { useEffect, useState, type SubmitEvent } from "react";

import { makeIdempotencyKey, MutationUserError, type Household } from "../../../shared/api";
import { errorMessage, formatTokyoDate, parseTokyoDateTimeLocal } from "../../../shared/lib";
import { recordSettlementTransfer } from "../api/settlement-mutations";
import {
  clearTransferIntent,
  getTransferIntent,
  saveTransferIntent,
  type TransferIntent,
  type SettlementIntentScope,
} from "./pending-ledger-mutations";
import { parseSettlementYen } from "./settlement-view";

export function useSettlementTransfer({
  household,
  intentScope,
  setPending,
  setError,
  setSuccess,
  onRecorded,
}: {
  household: Household;
  intentScope: SettlementIntentScope;
  setPending: (pending: boolean) => void;
  setError: (error: string) => void;
  setSuccess: (success: string) => void;
  onRecorded: () => Promise<void>;
}) {
  const [pendingTransfer, setPendingTransfer] = useState<TransferIntent | null>(null);
  const [transferOpen, setTransferOpen] = useState(false);
  const [transferFrom, setTransferFrom] = useState(household.members[0]?.id ?? "");
  const [transferTo, setTransferTo] = useState(household.members[1]?.id ?? "");
  const [transferKind, setTransferKind] = useState<"ADVANCE" | "LOAN" | "GIFT">("ADVANCE");
  const [transferAmount, setTransferAmount] = useState("");
  const [transferDateInput, setTransferDate] = useState<string | null>(null);
  const [today, setToday] = useState(() => formatTokyoDate(new Date().toISOString()));
  const transferDate = transferDateInput ?? today;
  const transferOccurredAt = parseTokyoDateTimeLocal(`${transferDate}T00:00`);
  const invalidTransferDate =
    !transferOccurredAt ||
    formatTokyoDate(transferOccurredAt) !== transferDate ||
    transferDate > today;
  const [transferDescription, setTransferDescription] = useState("");
  const [transferPaymentAccountId, setTransferPaymentAccountId] = useState("");
  const [transferDestinationAccountId, setTransferDestinationAccountId] = useState("");
  const [hasUnsavedTransfer, setHasUnsavedTransfer] = useState(false);
  const hasPendingTransfer = Boolean(pendingTransfer);

  useEffect(() => {
    //保存済み送金意図の復元と同期setStateはeffect直後ではなくマイクロタスクで走らせる
    queueMicrotask(() => {
      try {
        const transfer = getTransferIntent(intentScope);
        setPendingTransfer(transfer?.input.kind === "REPAYMENT" ? null : transfer);
        if (transfer) {
          const input = transfer.input;
          if (input.kind !== "REPAYMENT") {
            setTransferKind(input.kind);
            setTransferFrom(input.fromMemberId);
            setTransferTo(input.toMemberId);
            setTransferAmount(String(input.amountYen));
            setTransferDate(formatTokyoDate(input.occurredAt));
            setTransferDescription(input.description);
            setTransferPaymentAccountId(input.paymentAccountId ?? "");
            setTransferDestinationAccountId(input.destinationAccountId ?? "");
            setTransferOpen(true);
          } else {
            setTransferOpen(false);
          }
          setHasUnsavedTransfer(false);
        }
      } catch (reason) {
        setError(errorMessage(reason));
      }
    });
  }, [intentScope, setError]);

  const markUnsaved = () => setHasUnsavedTransfer(true);
  const toggle = () => {
    setToday(formatTokyoDate(new Date().toISOString()));
    setTransferOpen((open) => !open);
  };
  const swapParticipants = () => {
    if (hasPendingTransfer || !transferFrom || !transferTo) return;
    setTransferFrom(transferTo);
    setTransferTo(transferFrom);
    // 送金の向きが変わると、それまで指定した口座は元の送金元と送金先に対応しなくなる。
    setTransferPaymentAccountId("");
    setTransferDestinationAccountId("");
    markUnsaved();
  };
  const prepareLoan = () => {
    setToday(formatTokyoDate(new Date().toISOString()));
    markUnsaved();
    setTransferKind("LOAN");
    setTransferAmount("");
    setTransferDescription("");
    setError("");
    setTransferOpen(true);
  };
  const save = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    setPending(true);
    setError("");
    setSuccess("");
    try {
      const existingIntent = getTransferIntent(intentScope);
      if (existingIntent?.input.kind === "REPAYMENT") {
        throw new Error("貸付残高から返済を再試行してください");
      }
      const amountYen = existingIntent?.input.amountYen ?? parseSettlementYen(transferAmount);
      const occurredAt = existingIntent?.input.occurredAt ?? transferOccurredAt;
      if (
        amountYen === null ||
        occurredAt === null ||
        (!existingIntent &&
          (!transferFrom || !transferTo || transferFrom === transferTo || invalidTransferDate))
      ) {
        return;
      }
      const idempotencyKey = makeIdempotencyKey();
      const intent = existingIntent ?? {
        idempotencyKey,
        input: {
          householdId: household.id,
          fromMemberId: transferFrom,
          toMemberId: transferTo,
          paymentAccountId: transferPaymentAccountId || null,
          destinationAccountId: transferDestinationAccountId || null,
          amountYen,
          occurredAt,
          description: transferDescription.trim() || "メンバー間の送金",
          idempotencyKey,
          kind: transferKind,
        },
      };
      saveTransferIntent(intentScope, intent);
      setPendingTransfer(intent);
      if (intent.input.kind === "REPAYMENT") {
        throw new Error("貸付残高から返済を再試行してください");
      }
      await recordSettlementTransfer(intent.input);
      clearTransferIntent(intentScope);
      setPendingTransfer(null);
      setTransferAmount("");
      setTransferDate(null);
      setTransferDescription("");
      setTransferPaymentAccountId("");
      setTransferDestinationAccountId("");
      setTransferOpen(false);
      setHasUnsavedTransfer(false);
      setSuccess("送金を記録しました");
      await onRecorded();
    } catch (reason) {
      // 業務エラーで失敗した intent を残すと、入力を直しても同じ失敗が再送され続けるため破棄する。
      if (reason instanceof MutationUserError) {
        clearTransferIntent(intentScope);
        setPendingTransfer(null);
      }
      setError(errorMessage(reason));
    } finally {
      setPending(false);
    }
  };

  return {
    hasPendingTransfer,
    hasUnsavedTransfer,
    invalidTransferDate,
    markUnsaved,
    maxTransferDate: today,
    pendingTransfer,
    prepareLoan,
    save,
    swapParticipants,
    transferAmount,
    transferDate,
    transferDescription,
    transferDestinationAccountId,
    transferFrom,
    transferKind,
    transferOpen,
    transferPaymentAccountId,
    transferTo,
    toggle,
    setTransferAmount,
    setTransferDate,
    setTransferDescription,
    setTransferDestinationAccountId,
    setTransferFrom,
    setTransferKind,
    setTransferOpen,
    setTransferPaymentAccountId,
    setTransferTo,
  };
}
