import { useCallback, useEffect, useRef, useState, type SubmitEvent } from "react";

import { makeIdempotencyKey, MutationUserError } from "../../../shared/api";
import {
  errorMessage,
  parsePositiveYen,
  parseTokyoDateTimeLocal,
} from "../../../shared/lib";
import {
  readAccountActivity,
  readMoreAccountIncomes,
  readMoreAccountMovements,
  recordAccountActivityIncome,
  recordAccountActivityMovement,
  type AccountActivityIncome,
  type AccountActivityMovement,
} from "../api/account-activity";
import {
  clearAccountIncomeIntent,
  clearAccountMovementIntent,
  getAccountIncomeIntent,
  getAccountMovementIntent,
  saveAccountIncomeIntent,
  saveAccountMovementIntent,
  type AccountIncomeIntent,
  type AccountMovementIntent,
} from "./pending-account-mutations";

const localDateTime = () => {
  const date = new Date(Date.now() - new Date().getTimezoneOffset() * 60_000);
  return date.toISOString().slice(0, 16);
};

const localDateTimeFromIso = (value: string) => {
  const date = new Date(Date.parse(value) - new Date().getTimezoneOffset() * 60_000);
  return date.toISOString().slice(0, 16);
};

export function useAccountActivity({
  householdId,
  accounts,
  enabled = true,
  onNotice,
  onFormClean,
  onPendingChange,
  onRecorded,
}: {
  householdId: string;
  accounts: { id: string; kind: string }[];
  enabled?: boolean;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onFormClean: (formID: string) => void;
  onPendingChange: (pending: boolean) => void;
  onRecorded: () => void | Promise<void>;
}) {
  const onNoticeRef = useRef(onNotice);
  const [movements, setMovements] = useState<AccountActivityMovement[]>([]);
  const [incomes, setIncomes] = useState<AccountActivityIncome[]>([]);
  const [movementCursor, setMovementCursor] = useState<string | null>(null);
  const [incomeCursor, setIncomeCursor] = useState<string | null>(null);
  const [movementHasNextPage, setMovementHasNextPage] = useState(false);
  const [incomeHasNextPage, setIncomeHasNextPage] = useState(false);
  const [movementPageLoading, setMovementPageLoading] = useState(false);
  const [incomePageLoading, setIncomePageLoading] = useState(false);
  const [movementPageError, setMovementPageError] = useState("");
  const [incomePageError, setIncomePageError] = useState("");
  const [incomeAccountId, setIncomeAccountId] = useState("");
  const [incomeAmount, setIncomeAmount] = useState("");
  const [incomeDescription, setIncomeDescription] = useState("");
  const [incomeDate, setIncomeDate] = useState(localDateTime);
  const [movementKindSelection, setMovementKind] = useState<"TRANSFER" | "CARD_BILL_PAYMENT">(
    "TRANSFER",
  );
  const [movementFromSelection, setMovementFromSelection] = useState("");
  const [movementToSelection, setMovementToSelection] = useState("");
  const [movementAmount, setMovementAmount] = useState("");
  const [movementDescription, setMovementDescription] = useState("");
  const [movementDate, setMovementDate] = useState(localDateTime);
  const [pendingIncomeIntent, setPendingIncomeIntent] = useState<AccountIncomeIntent | null>(null);
  const [pendingMovementIntent, setPendingMovementIntent] = useState<AccountMovementIntent | null>(
    null,
  );
  const [pending, setPending] = useState(false);

  useEffect(() => {
    onNoticeRef.current = onNotice;
  }, [onNotice]);

  const refresh = useCallback(async () => {
    const result = await readAccountActivity(householdId);
    setMovements(result.movements.edges.map((edge) => edge.node));
    setMovementCursor(result.movements.pageInfo.endCursor);
    setMovementHasNextPage(result.movements.pageInfo.hasNextPage);
    setIncomes(result.incomes.edges.map((edge) => edge.node));
    setIncomeCursor(result.incomes.pageInfo.endCursor);
    setIncomeHasNextPage(result.incomes.pageInfo.hasNextPage);
  }, [householdId]);

  //世帯ごとの入出金意図(intent)を読み込んでフォームを復元し、履歴を再取得する。awaitで非同期化してeffectの同期実行中のsetStateを避ける
  useEffect(() => {
    if (!enabled) return;
    void (async () => {
      const incomeIntent = await Promise.resolve(getAccountIncomeIntent(householdId));
      if (incomeIntent) {
        setPendingIncomeIntent(incomeIntent);
        setIncomeAccountId(incomeIntent.input.accountId);
        setIncomeAmount(String(incomeIntent.input.amountYen));
        setIncomeDate(localDateTimeFromIso(incomeIntent.input.occurredAt));
        setIncomeDescription(incomeIntent.input.description);
      } else {
        setPendingIncomeIntent(null);
      }
      const movementIntent = getAccountMovementIntent(householdId);
      if (movementIntent) {
        setPendingMovementIntent(movementIntent);
        setMovementKind(movementIntent.input.kind);
        setMovementFromSelection(movementIntent.input.fromAccountId);
        setMovementToSelection(movementIntent.input.toAccountId);
        setMovementAmount(String(movementIntent.input.amountYen));
        setMovementDate(localDateTimeFromIso(movementIntent.input.occurredAt));
        setMovementDescription(movementIntent.input.description);
      } else {
        setPendingMovementIntent(null);
      }
      await refresh();
    })().catch((reason) => onNoticeRef.current(errorMessage(reason), "error"));
  }, [enabled, householdId, refresh]);

  const canTransfer = accounts.filter((account) => account.kind !== "CARD").length > 1;
  const canPayCard =
    accounts.some((account) => account.kind === "BANK") &&
    accounts.some((account) => account.kind === "CARD");
  const movementKind =
    pendingMovementIntent?.input.kind ??
    (movementKindSelection === "TRANSFER" && !canTransfer && canPayCard
      ? "CARD_BILL_PAYMENT"
      : movementKindSelection === "CARD_BILL_PAYMENT" && !canPayCard && canTransfer
        ? "TRANSFER"
        : movementKindSelection);
  const sourceAccounts = accounts.filter((account) =>
    movementKind === "TRANSFER" ? account.kind !== "CARD" : account.kind === "BANK",
  );
  const movementFrom = sourceAccounts.some((account) => account.id === movementFromSelection)
    ? movementFromSelection
    : (sourceAccounts[0]?.id ?? "");
  const destinationAccounts = accounts.filter((account) =>
    movementKind === "TRANSFER"
      ? account.kind !== "CARD" && account.id !== movementFrom
      : account.kind === "CARD",
  );
  const movementTo = destinationAccounts.some((account) => account.id === movementToSelection)
    ? movementToSelection
    : (destinationAccounts[0]?.id ?? "");

  const loadMoreMovements = async () => {
    if (!movementCursor || movementPageLoading) return;
    setMovementPageLoading(true);
    setMovementPageError("");
    try {
      const result = await readMoreAccountMovements(householdId, movementCursor);
      setMovements((current) => [...current, ...result.edges.map((edge) => edge.node)]);
      setMovementCursor(result.pageInfo.endCursor);
      setMovementHasNextPage(result.pageInfo.hasNextPage);
    } catch {
      setMovementPageError("口座移動履歴を読み込めませんでした。");
    } finally {
      setMovementPageLoading(false);
    }
  };

  const loadMoreIncomes = async () => {
    if (!incomeCursor || incomePageLoading) return;
    setIncomePageLoading(true);
    setIncomePageError("");
    try {
      const result = await readMoreAccountIncomes(householdId, incomeCursor);
      setIncomes((current) => [...current, ...result.edges.map((edge) => edge.node)]);
      setIncomeCursor(result.pageInfo.endCursor);
      setIncomeHasNextPage(result.pageInfo.hasNextPage);
    } catch {
      setIncomePageError("入金履歴を読み込めませんでした。");
    } finally {
      setIncomePageLoading(false);
    }
  };

  const saveIncome = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!pendingIncomeIntent) {
      if (!incomeAccountId) return;
      if (parsePositiveYen(incomeAmount) === null || parseTokyoDateTimeLocal(incomeDate) === null) {
        onNoticeRef.current("金額は1円以上の整数で、日付は正しい日時で入力してください", "error");
        return;
      }
    }
    setPending(true);
    onPendingChange(true);
    try {
      const intent =
        pendingIncomeIntent ??
        (() => {
          const idempotencyKey = makeIdempotencyKey();
          const amountYen = parsePositiveYen(incomeAmount);
          const occurredAt = parseTokyoDateTimeLocal(incomeDate);
          if (amountYen === null || occurredAt === null) {
            throw new Error("金額と日付を確認してください");
          }
          return {
            idempotencyKey,
            input: {
              householdId,
              accountId: incomeAccountId,
              amountYen,
              occurredAt,
              description: incomeDescription.trim(),
              idempotencyKey,
            },
          };
        })();
      saveAccountIncomeIntent(householdId, intent);
      setPendingIncomeIntent(intent);
      await recordAccountActivityIncome(intent.input);
      clearAccountIncomeIntent(householdId);
      setPendingIncomeIntent(null);
      onFormClean("account-income");
      setIncomeAmount("");
      setIncomeDescription("");
      setIncomeDate(localDateTime());
      await refresh();
      await onRecorded();
      onNoticeRef.current("入金を記録しました", "success");
    } catch (reason) {
      if (reason instanceof MutationUserError) {
        clearAccountIncomeIntent(householdId);
        setPendingIncomeIntent(null);
      }
      onNoticeRef.current(errorMessage(reason), "error");
    } finally {
      setPending(false);
      onPendingChange(false);
    }
  };

  const saveMovement = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!pendingMovementIntent) {
      if (!movementFrom || !movementTo || movementFrom === movementTo) return;
      if (
        parsePositiveYen(movementAmount) === null ||
        parseTokyoDateTimeLocal(movementDate) === null
      ) {
        onNoticeRef.current("金額は1円以上の整数で、日付は正しい日時で入力してください", "error");
        return;
      }
    }
    setPending(true);
    onPendingChange(true);
    try {
      const intent =
        pendingMovementIntent ??
        (() => {
          const idempotencyKey = makeIdempotencyKey();
          const amountYen = parsePositiveYen(movementAmount);
          const occurredAt = parseTokyoDateTimeLocal(movementDate);
          if (amountYen === null || occurredAt === null) {
            throw new Error("金額と日付を確認してください");
          }
          return {
            idempotencyKey,
            input: {
              householdId,
              kind: movementKind,
              fromAccountId: movementFrom,
              toAccountId: movementTo,
              amountYen,
              occurredAt,
              description: movementDescription.trim(),
              idempotencyKey,
            },
          };
        })();
      saveAccountMovementIntent(householdId, intent);
      setPendingMovementIntent(intent);
      await recordAccountActivityMovement(intent.input);
      clearAccountMovementIntent(householdId);
      setPendingMovementIntent(null);
      onFormClean("account-movement");
      setMovementAmount("");
      setMovementDescription("");
      setMovementDate(localDateTime());
      await refresh();
      await onRecorded();
      onNoticeRef.current(
        movementKind === "TRANSFER" ? "口座移動を記録しました" : "カード請求の支払いを記録しました",
        "success",
      );
    } catch (reason) {
      if (reason instanceof MutationUserError) {
        clearAccountMovementIntent(householdId);
        setPendingMovementIntent(null);
      }
      onNoticeRef.current(errorMessage(reason), "error");
    } finally {
      setPending(false);
      onPendingChange(false);
    }
  };

  return {
    movements,
    incomes,
    movementHasNextPage,
    incomeHasNextPage,
    movementPageLoading,
    incomePageLoading,
    movementPageError,
    incomePageError,
    incomeAccountId,
    setIncomeAccountId,
    incomeAmount,
    setIncomeAmount,
    incomeDescription,
    setIncomeDescription,
    incomeDate,
    setIncomeDate,
    movementKind,
    canTransfer,
    canPayCard,
    setMovementKind,
    movementFrom,
    setMovementFrom: setMovementFromSelection,
    movementTo,
    setMovementTo: setMovementToSelection,
    movementAmount,
    setMovementAmount,
    movementDescription,
    setMovementDescription,
    movementDate,
    setMovementDate,
    pendingIncomeIntent,
    pendingMovementIntent,
    pending,
    loadMoreMovements,
    loadMoreIncomes,
    saveIncome,
    saveMovement,
  };
}
