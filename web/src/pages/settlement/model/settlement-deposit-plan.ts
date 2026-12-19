import type { SettlementWithEvidence } from "../api/read-settlement";

import { isSharedPool, type Household } from "../../../shared/api";

type SharedContext = Pick<Household, "pools" | "accounts">;

export function sharedDepositDestination(
  { pools, accounts }: SharedContext,
  actuals: Pick<
    SettlementWithEvidence["actuals"],
    "sharedCarryYen" | "sharedDepositsYen" | "sharedExpensesYen"
  >,
) {
  const sharedIds = new Set(pools.filter(isSharedPool).map(({ id }) => id));
  const bankCount = accounts.filter(
    ({ kind, poolId }) => kind === "BANK" && poolId && sharedIds.has(poolId),
  ).length;
  if (sharedIds.size > 1 || bankCount > 1) return "multiple";
  return pools.some(({ __typename }) => __typename === "SharedPool") ||
    actuals.sharedCarryYen !== 0 ||
    actuals.sharedDepositsYen !== 0 ||
    actuals.sharedExpensesYen !== 0
    ? "shared"
    : "unrecorded";
}

export function settlementDepositPlan(
  actuals: SettlementWithEvidence["actuals"],
  pending: readonly { memberId: string; amountDueDifferenceYen: number }[],
) {
  const pendingById = new Map(
    pending.map(({ memberId, amountDueDifferenceYen }) => [memberId, amountDueDifferenceYen]),
  );
  return actuals.members.flatMap(({ memberId, memberName, netYen }) => {
    if (!Number.isSafeInteger(netYen)) return [];
    const amountYen = Math.max(-netYen, 0);
    const pendingYen = Math.max(-netYen + (pendingById.get(memberId) ?? 0), 0);
    if (!amountYen && !pendingYen) return [];
    return {
      memberId,
      memberName: memberName || "元メンバー",
      amountYen,
      pendingYen: Number.isSafeInteger(pendingYen) && pendingYen !== amountYen ? pendingYen : null,
    };
  });
}
