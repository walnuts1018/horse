import { useEffect, useState } from "react";

import {
  isSharedPool,
  makeIdempotencyKey,
  type Household,
  type Settlement,
} from "../../../shared/api";
import { errorMessage, japanMonth } from "../../../shared/lib";
import { recordSettlementFunding } from "../api/settlement-mutations";
import {
  clearFundingIntent,
  getFundingAccountDefaults,
  getFundingIntent,
  saveFundingAccountDefaults,
  saveFundingIntent,
  type FundingIntent,
} from "./pending-ledger-mutations";
import { parseSettlementYen } from "./settlement-view";

export function useSettlementFunding({
  household,
  settlement,
  period,
  setPending,
  setError,
  setSuccess,
  onRecorded,
}: {
  household: Household;
  settlement: Settlement | null;
  period: string;
  setPending: (pending: boolean) => void;
  setError: (error: string) => void;
  setSuccess: (success: string) => void;
  onRecorded: () => Promise<void>;
}) {
  const [initialAccountDefaults] = useState(() => getValidFundingAccountDefaults(household));
  const [currentMonth, setCurrentMonth] = useState(() => japanMonth(new Date()));
  const [pendingFunding, setPendingFunding] = useState<Record<string, FundingIntent>>({});
  const [fundingAmounts, setFundingAmounts] = useState<Partial<Record<string, string>>>({});
  const [fundingSourceAccounts, setFundingSourceAccounts] = useState<Record<string, string>>(
    initialAccountDefaults.sourceAccountIdsByMember,
  );
  const [fundingDestinationAccountId, setFundingDestinationAccountId] = useState(
    initialAccountDefaults.destinationAccountId,
  );
  const [savedFundingSourceAccounts, setSavedFundingSourceAccounts] = useState<
    Record<string, string>
  >(initialAccountDefaults.sourceAccountIdsByMember);
  const [savedFundingDestinationAccountId, setSavedFundingDestinationAccountId] = useState(
    initialAccountDefaults.destinationAccountId,
  );
  useEffect(() => {
    const updateMonth = () => setCurrentMonth(japanMonth(new Date()));
    const timer = window.setInterval(updateMonth, 60_000);
    document.addEventListener("visibilitychange", updateMonth);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", updateMonth);
    };
  }, []);
  const hasUnsavedFunding =
    household.members.some(
      (member) =>
        (fundingSourceAccounts[member.id] ?? "") !== (savedFundingSourceAccounts[member.id] ?? ""),
    ) ||
    fundingDestinationAccountId !== savedFundingDestinationAccountId ||
    (settlement?.lines.some(
      (line) =>
        fundingAmounts[line.memberId] != null &&
        fundingAmounts[line.memberId] !== String(line.amountDueYen),
    ) ??
      false);

  useEffect(() => {
    //保存済み入金意図の復元と同期setStateはeffect直後ではなくマイクロタスクで走らせる
    queueMicrotask(() => {
      try {
        const funding: Record<string, FundingIntent> = {};
        for (const member of household.members) {
          const intent = getFundingIntent(household.id, member.id);
          if (intent) funding[member.id] = intent;
        }
        setPendingFunding(funding);
      } catch (reason) {
        setError(errorMessage(reason));
      }
    });
  }, [household.id, household.members, setError]);

  useEffect(() => {
    const defaults = getValidFundingAccountDefaults(household);
    setFundingSourceAccounts(defaults.sourceAccountIdsByMember);
    setSavedFundingSourceAccounts(defaults.sourceAccountIdsByMember);
    setFundingDestinationAccountId(defaults.destinationAccountId);
    setSavedFundingDestinationAccountId(defaults.destinationAccountId);
    setFundingAmounts({});
  }, [household]);

  const record = async (memberId: string) => {
    const line = settlement?.lines.find((row) => row.memberId === memberId);
    let existingIntent: FundingIntent | null;
    try {
      existingIntent = getFundingIntent(household.id, memberId);
    } catch (reason) {
      setError(errorMessage(reason));
      return;
    }
    const occurredAt = new Date();
    if (
      !existingIntent &&
      (settlement?.__typename !== "OpenSettlement" ||
        japanMonth(occurredAt) !== period ||
        !line ||
        line.amountDueYen <= 0)
    ) {
      return;
    }
    const amountText = fundingAmounts[memberId] ?? String(line?.amountDueYen ?? 0);
    const amountYen = existingIntent?.input.amountYen ?? parseSettlementYen(amountText);
    const sourceAccountId = fundingSourceAccounts[memberId] ?? "";
    const destinationAccountId = fundingDestinationAccountId;
    if (amountYen === null) {
      setError("入金額を確認してください");
      return;
    }
    setPending(true);
    setError("");
    setSuccess("");
    try {
      const idempotencyKey = makeIdempotencyKey();
      let intent = existingIntent;
      if (!intent) {
        const fundingTarget = resolveFundingTarget(household, destinationAccountId);
        intent = {
          idempotencyKey,
          input: {
            householdId: household.id,
            memberId,
            idempotencyKey,
            poolId: fundingTarget.poolId,
            amountYen,
            occurredAt: occurredAt.toISOString(),
            ...(sourceAccountId ? { sourceAccountId } : {}),
            ...(fundingTarget.destinationAccountId
              ? { destinationAccountId: fundingTarget.destinationAccountId }
              : {}),
          },
        };
      }
      if (!intent.input.poolId) throw new Error("入金先のプールがありません");
      saveFundingIntent(household.id, memberId, intent);
      setPendingFunding((current) => ({ ...current, [memberId]: intent }));
      await recordSettlementFunding(intent.input);
      clearFundingIntent(household.id, memberId);
      setPendingFunding((current) => {
        const next = { ...current };
        delete next[memberId];
        return next;
      });
      setFundingAmounts((current) => {
        const next = { ...current };
        delete next[memberId];
        return next;
      });
      setSavedFundingSourceAccounts((current) => ({
        ...current,
        [memberId]: intent.input.sourceAccountId ?? "",
      }));
      setSavedFundingDestinationAccountId(intent.input.destinationAccountId ?? "");
      saveFundingAccountDefaults(household.id, {
        sourceAccountIdsByMember: {
          ...savedFundingSourceAccounts,
          [memberId]: intent.input.sourceAccountId ?? "",
        },
        destinationAccountId: intent.input.destinationAccountId ?? "",
      });
      setSuccess("入金を記録しました");
      await onRecorded();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setPending(false);
    }
  };

  const restore = (memberId: string) => {
    setFundingAmounts((current) => {
      const next = { ...current };
      delete next[memberId];
      return next;
    });
    setFundingSourceAccounts((current) => ({
      ...current,
      [memberId]: savedFundingSourceAccounts[memberId] ?? "",
    }));
    setFundingDestinationAccountId(savedFundingDestinationAccountId);
  };

  return {
    canRecordFunding:
      settlement?.__typename === "OpenSettlement" &&
      currentMonth === period &&
      household.pools.some(isSharedPool),
    fundingDestinationAccountId,
    fundingAmounts,
    fundingSourceAccounts,
    hasUnsavedFunding,
    pendingFunding,
    record,
    restore,
    savedFundingDestinationAccountId,
    savedFundingSourceAccounts,
    setFundingDestinationAccountId,
    setFundingAmounts,
    setFundingSourceAccounts,
  };
}

export function resolveFundingTarget(
  household: Pick<Household, "pools" | "accounts">,
  destinationAccountId: string,
) {
  if (destinationAccountId) {
    const account = household.accounts.find((candidate) => candidate.id === destinationAccountId);
    const pool = household.pools.find((candidate) => candidate.id === account?.poolId);
    if (!account || account.kind === "CARD" || !pool || !isSharedPool(pool)) {
      throw new Error("選択した入金先口座は共用プールに属していません");
    }
    return { poolId: pool.id, destinationAccountId: account.id };
  }

  const pool = household.pools.find(isSharedPool);
  if (!pool) throw new Error("入金先のプールがありません");
  return { poolId: pool.id, destinationAccountId: undefined };
}

function getValidFundingAccountDefaults(household: Household) {
  const stored = getFundingAccountDefaults(household.id);
  const sharedPoolIds = new Set(
    household.pools
      .filter(
        (pool) => pool.__typename === "SharedPool" || pool.__typename === "UnconfiguredSharedPool",
      )
      .map((pool) => pool.id),
  );
  const sourceAccountIdsByMember: Record<string, string> = {};
  for (const member of household.members) {
    const accountId = stored?.sourceAccountIdsByMember[member.id];
    if (!accountId) continue;
    const account = household.accounts.find((candidate) => candidate.id === accountId);
    const pool = household.pools.find((candidate) => candidate.id === account?.poolId);
    if (pool?.__typename === "PersonalPool" && pool.ownerMemberId === member.id) {
      sourceAccountIdsByMember[member.id] = accountId;
    }
  }
  const destination = household.accounts.find(
    (account) =>
      account.id === stored?.destinationAccountId &&
      account.poolId != null &&
      sharedPoolIds.has(account.poolId) &&
      account.kind !== "CARD",
  );
  return {
    sourceAccountIdsByMember,
    destinationAccountId: destination?.id ?? "",
  };
}
