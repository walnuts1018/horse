import { useEffect, useRef, useState } from "react";

import {
  makeIdempotencyKey,
  MutationUserError,
  type Household,
  type Settlement,
} from "../../../shared/api";
import { errorMessage, formatTokyoDate, parseTokyoDateTimeLocal } from "../../../shared/lib";
import { recordSettlementFunding, recordSharedDeposit } from "../api/settlement-mutations";
import {
  clearFundingIntent,
  getFundingIntent,
  saveFundingIntent,
  type FundingIntent,
  type SettlementIntentScope,
} from "./pending-ledger-mutations";
import { parseSettlementYen } from "./settlement-view";

type FundingDraft = {
  memberId: string;
  amount: string;
  description: string;
  date: string | null;
};

const emptyDraft: FundingDraft = { memberId: "", amount: "", description: "", date: null };

export function useSettlementFunding({
  household,
  intentScope,
  settlement,
  setPending,
  setError,
  setSuccess,
  onRecorded,
}: {
  household: Household;
  intentScope: SettlementIntentScope;
  settlement: Settlement | null;
  setPending: (pending: boolean) => void;
  setError: (error: string) => void;
  setSuccess: (success: string) => void;
  onRecorded: () => Promise<void>;
}) {
  const [today, setToday] = useState(() => formatTokyoDate(new Date().toISOString()));
  const [pendingFunding, setPendingFunding] = useState<Record<string, FundingIntent>>({});
  const [draft, setDraft] = useState<FundingDraft>(emptyDraft);
  const [entryOpen, setEntryOpen] = useState(false);
  const [entryError, setEntryError] = useState("");
  const inFlight = useRef(false);
  const entryTrigger = useRef<HTMLButtonElement>(null);
  const memberId =
    draft.memberId || (household.members.length === 1 ? (household.members[0]?.id ?? "") : "");
  const amountYen = parseSettlementYen(draft.amount);
  const isOpen = settlement?.__typename === "OpenSettlement";
  const date = draft.date ?? today;
  const occurredAt = parseTokyoDateTimeLocal(`${date}T12:00`);
  const formIssue: "settlement" | "member" | "retry" | "date" | "amount" | null = !isOpen
    ? "settlement"
    : !household.members.some(({ id }) => id === memberId)
      ? "member"
      : pendingFunding[memberId]
        ? "retry"
        : occurredAt === null || date > today || formatTokyoDate(occurredAt) !== date
          ? "date"
          : amountYen === null
            ? "amount"
            : null;

  useEffect(() => {
    const updateMonth = () => setToday(formatTokyoDate(new Date().toISOString()));
    const timer = window.setInterval(updateMonth, 60_000);
    document.addEventListener("visibilitychange", updateMonth);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", updateMonth);
    };
  }, []);

  useEffect(() => {
    let active = true;
    queueMicrotask(() => {
      if (!active) return;
      try {
        const funding: Record<string, FundingIntent> = {};
        for (const member of household.members) {
          const intent = getFundingIntent(intentScope, member.id);
          if (intent) funding[member.id] = intent;
        }
        setPendingFunding(funding);
      } catch (reason) {
        setError(errorMessage(reason));
      }
    });
    return () => {
      active = false;
    };
  }, [household.members, intentScope, setError]);

  const patchDraft = (patch: Partial<FundingDraft>) => {
    setEntryError("");
    setDraft((current) => ({ ...current, ...patch }));
  };

  const send = async (intent: FundingIntent, fromDraft: boolean) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError("");
    setEntryError("");
    setSuccess("");
    const id = intent.input.memberId;
    let intentSaved = !fromDraft;
    const clear = () => {
      clearFundingIntent(intentScope, id);
      setPendingFunding((current) => {
        const next = { ...current };
        delete next[id];
        return next;
      });
    };
    try {
      saveFundingIntent(intentScope, id, intent);
      intentSaved = true;
      setPendingFunding((current) => ({ ...current, [id]: intent }));
      if ("poolId" in intent.input) {
        await recordSettlementFunding(intent.input);
      } else {
        await recordSharedDeposit(intent.input);
      }
      clear();
      if (fromDraft) {
        setDraft(emptyDraft);
        setEntryOpen(false);
      }
      setSuccess("入金を記録しました");
      await onRecorded();
    } catch (reason) {
      const rejected = reason instanceof MutationUserError;
      if (rejected && intentSaved) clear();
      if (!fromDraft) {
        setError(errorMessage(reason));
      } else if (rejected || !intentSaved) {
        setEntryError(errorMessage(reason));
      } else {
        setDraft(emptyDraft);
        setEntryOpen(false);
        setError(errorMessage(reason));
      }
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  };

  const record = async () => {
    const now = new Date().toISOString();
    const currentDate = formatTokyoDate(now);
    if (formIssue || amountYen === null || occurredAt === null || date > currentDate) return;
    try {
      if (getFundingIntent(intentScope, memberId)) {
        setEntryError("先にこのメンバーの未送信の入金を再試行してください");
        return;
      }
    } catch (reason) {
      setEntryError(errorMessage(reason));
      return;
    }
    const idempotencyKey = makeIdempotencyKey();
    const description = draft.description.trim();
    await send(
      {
        idempotencyKey,
        input: {
          householdId: household.id,
          memberId,
          amountYen,
          occurredAt: date === currentDate ? now : occurredAt,
          idempotencyKey,
          ...(description ? { description } : {}),
        },
      },
      true,
    );
  };

  const retry = async (id: string) => {
    try {
      const intent = getFundingIntent(intentScope, id);
      if (intent) await send(intent, false);
    } catch (reason) {
      setError(errorMessage(reason));
    }
  };

  const hasUnsavedFunding = Boolean(
    draft.amount || draft.memberId || draft.date || draft.description,
  );
  const openSuggestedDeposit = (id: string, amount: number, trigger: HTMLButtonElement) => {
    if (!isOpen || pendingFunding[id] || inFlight.current) return;
    if (hasUnsavedFunding && memberId !== id) return;
    entryTrigger.current = trigger;
    if (!hasUnsavedFunding) patchDraft({ memberId: id, amount: String(amount), date: null });
    setEntryOpen(true);
  };

  return {
    isOpen,
    entryTrigger,
    openSuggestedDeposit,
    date,
    maxDate: today,
    memberId,
    amount: draft.amount,
    description: draft.description,
    entryOpen,
    entryError,
    canSubmit: formIssue === null,
    formIssue,
    hasUnsavedFunding,
    pendingFunding,
    patchDraft,
    record,
    retry,
    setEntryOpen,
  };
}
