import { useEffect, useState } from "react";

import {
  isSharedPool,
  makeIdempotencyKey,
  MutationUserError,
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
      // 業務エラーで失敗した intent を残すと、入力を直しても同じ失敗が再送され続けるため破棄する。
      if (reason instanceof MutationUserError) {
        clearFundingIntent(household.id, memberId);
        setPendingFunding((current) => {
          const next = { ...current };
          delete next[memberId];
          return next;
        });
      }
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
    isCurrentOpen: settlement?.__typename === "OpenSettlement" && currentMonth === period,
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

export function fundingDestinations(household: Pick<Household, "pools" | "accounts">) {
  const sharedPools = household.pools.filter(isSharedPool);
  const sharedPoolIds = new Set(sharedPools.map(({ id }) => id));
  return {
    defaultPool: sharedPools.length === 1 ? sharedPools[0] : null,
    accounts: household.accounts.filter(
      (account): account is typeof account & { poolId: string } =>
        account.kind !== "CARD" && account.poolId != null && sharedPoolIds.has(account.poolId),
    ),
  };
}

export function resolveFundingTarget(
  household: Pick<Household, "pools" | "accounts">,
  destinationAccountId: string,
) {
  const { defaultPool, accounts } = fundingDestinations(household);
  if (destinationAccountId) {
    const account = accounts.find(({ id }) => id === destinationAccountId);
    if (!account) throw new Error("入金先を選び直してください");
    return { poolId: account.poolId, destinationAccountId: account.id };
  }
  if (!defaultPool) throw new Error("入金先を選んでください");
  return { poolId: defaultPool.id, destinationAccountId: undefined };
}

function getValidFundingAccountDefaults(household: Household) {
  const stored = getFundingAccountDefaults(household.id);
  const { accounts: destinationAccounts } = fundingDestinations(household);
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
  const destination = destinationAccounts.find(({ id }) => id === stored?.destinationAccountId);
  return {
    sourceAccountIdsByMember,
    destinationAccountId: destination?.id ?? "",
  };
}
