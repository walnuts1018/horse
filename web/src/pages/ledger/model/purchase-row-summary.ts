import type { Household, Purchase, SourceKind } from "../../../shared/api";

import { formatYen } from "../../../shared/lib";
import { pendingReasonLabels, sourceLabels } from "./ledger-search";

export const purchaseReviewLabel = (status: Purchase["reviewStatus"]) => {
  switch (status) {
    case "CONFIRMED":
      return "確定";
    case "REJECTED":
      return "却下";
    case "DELETED":
      return "削除済み";
    case "PENDING":
    case "%future added value":
    case undefined:
      return "未確認";
  }
};

export function purchaseHeading(purchase: Purchase) {
  return (
    purchase.merchant.trim() || purchase.items.find(({ name }) => name.trim())?.name || "店名なし"
  );
}

export function purchaseRowSummary(purchase: Purchase, members: Household["members"]) {
  const memberName = (id: string) =>
    members.find((member) => member.id === id)?.displayName ?? "メンバー";
  const payerName = (payer: Purchase["payer"]) =>
    payer?.kind === "SHARED"
      ? "共用口座"
      : payer?.kind === "MEMBER" && payer.memberId
        ? memberName(payer.memberId)
        : "未確認";
  const totals = new Map<string, number>();
  let incompleteAllocation = false;
  for (const item of purchase.items) {
    const allocations = item.memberAllocations ?? [];
    if (!allocations.length && item.amountYen !== 0) incompleteAllocation = true;
    for (const { memberId, amountYen } of allocations) {
      totals.set(memberId, (totals.get(memberId) ?? 0) + amountYen);
    }
  }
  const originalShares = [...totals]
    .filter(([, amount]) => amount !== 0)
    .map(([id, amount]) => ({ id, label: `${memberName(id)} ${formatYen(amount)}` }));
  if (incompleteAllocation) originalShares.push({ id: "unset", label: "未設定" });
  const adjusted =
    purchase.reviewStatus === "CONFIRMED" && Boolean(purchase.recordedAdjustments?.length);
  const effective = purchase.effectiveSettlement;
  const original = adjusted
    ? { payer: payerName(purchase.payer), shares: originalShares, totalYen: purchase.totalYen }
    : null;
  const payer = effective
    ? payerName(effective.payer)
    : adjusted
      ? "確認できません"
      : payerName(purchase.payer);
  const shares = effective
    ? effective.memberAmounts
        .filter(({ amountYen }) => amountYen !== 0)
        .map(({ memberId, amountYen }) => ({
          id: memberId,
          label: `${memberName(memberId)} ${formatYen(amountYen)}`,
        }))
    : adjusted
      ? [{ id: "unavailable", label: "確認できません" }]
      : originalShares;
  const reasons: string[] = [];
  if (purchase.reviewStatus === "PENDING") {
    if (purchase.payer?.kind !== "MEMBER" && purchase.payer?.kind !== "SHARED") {
      reasons.push(pendingReasonLabels.UNKNOWN_PAYER);
    }
    if (incompleteAllocation) reasons.push(pendingReasonLabels.MISSING_ALLOCATION);
    if (!reasons.length) reasons.push(pendingReasonLabels.NEEDS_REVIEW);
  }

  const evidence = purchase.hasEvidence
    ? [...new Set(purchase.sourceKinds)]
        .filter((kind): kind is SourceKind => Object.hasOwn(sourceLabels, kind))
        .map((kind) => sourceLabels[kind])
        .join("・") || "資料あり"
    : null;
  return {
    payer,
    shares,
    reasons,
    evidence,
    original,
    totalYen: effective?.totalYen ?? purchase.totalYen,
  };
}
