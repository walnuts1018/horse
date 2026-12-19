import type { Household, Purchase, PurchaseMemberWeight } from "../../../shared/api";
import type { CorrectRecordedPurchaseInput } from "../api/correct-recorded-purchase";

import { MAX_YEN } from "../../../shared/lib";

export type RecordedPayer =
  | { kind: "MEMBER"; memberId: string }
  | { kind: "SHARED" }
  | { kind: "UNKNOWN" };

export type CorrectionBaseline = {
  totalYen: number;
  payer: RecordedPayer;
  weights?: PurchaseMemberWeight[];
  memberAmounts?: { memberId: string; amountYen: number }[];
};

export const correctionWeightMax = 2_147_483_647;

function validWeights(weights: readonly PurchaseMemberWeight[]) {
  return weights.every(
    ({ weight }) => Number.isInteger(weight) && weight >= 0 && weight <= correctionWeightMax,
  );
}

function sameWeights(
  left: readonly PurchaseMemberWeight[],
  right: readonly PurchaseMemberWeight[],
) {
  const first = new Map(
    left
      .filter(({ weight }) => weight > 0)
      .map(({ memberId, weight }) => [memberId, BigInt(weight)]),
  );
  const second = new Map(
    right
      .filter(({ weight }) => weight > 0)
      .map(({ memberId, weight }) => [memberId, BigInt(weight)]),
  );
  const known = first.entries().next().value;
  if (!known || first.size !== second.size) return false;
  const [key, original] = known;
  const candidate = second.get(key);
  if (candidate === undefined) return false;
  for (const [member, weight] of first) {
    const comparison = second.get(member);
    if (comparison === undefined || comparison * original !== weight * candidate) return false;
  }
  return true;
}

export function payerValue(payer: RecordedPayer) {
  switch (payer.kind) {
    case "MEMBER":
      return `member:${payer.memberId}`;
    case "SHARED":
      return "shared";
    case "UNKNOWN":
      return "unknown";
  }
}

export function initialCorrectionBaseline(
  purchase: Pick<Purchase, "payer" | "totalYen" | "items">,
  members: readonly Pick<Household["members"][number], "id">[],
): CorrectionBaseline {
  const originalPayer = purchase.payer;
  const payer: RecordedPayer =
    originalPayer?.kind === "MEMBER" && originalPayer.memberId
      ? { kind: "MEMBER", memberId: originalPayer.memberId }
      : originalPayer?.kind === "SHARED"
        ? { kind: "SHARED" }
        : { kind: "UNKNOWN" };
  const amounts = new Map<string, number>();
  const splits = purchase.items.map(({ memberAllocations }) => memberAllocations ?? []);
  const fullyKnown =
    splits.length > 0 &&
    purchase.items.every((item, index) => {
      const allocations = splits[index] ?? [];
      return (
        allocations.length > 0 &&
        allocations.reduce((sum, { amountYen }) => sum + amountYen, 0) === item.amountYen
      );
    });
  if (fullyKnown) {
    for (const split of splits) {
      for (const { memberId, amountYen } of split)
        amounts.set(memberId, (amounts.get(memberId) ?? 0) + amountYen);
    }
  }
  const first = splits[0];
  const memberIds = new Set(members.map(({ id }) => id));
  const uniform =
    fullyKnown &&
    first &&
    splits.every((split) => validWeights(split) && sameWeights(first, split)) &&
    first.every(({ memberId }) => memberIds.has(memberId));
  const weights = uniform ? first.map(({ memberId, weight }) => ({ memberId, weight })) : undefined;
  return {
    totalYen: purchase.totalYen,
    payer,
    weights,
    memberAmounts: fullyKnown
      ? [...amounts].map(([memberId, amountYen]) => ({ memberId, amountYen }))
      : undefined,
  };
}

type CorrectionValues = {
  amount: string;
  payer: string;
  weights?: Record<string, string>;
};

type CorrectionChanges = Pick<
  CorrectRecordedPurchaseInput,
  "replacementTotalYen" | "payer" | "memberAllocations"
>;

export function correctionChanges(
  original: CorrectionBaseline,
  values: CorrectionValues,
): { changes: CorrectionChanges | null; issue?: string } {
  const total = Number(values.amount);
  if (!values.amount.trim() || !Number.isSafeInteger(total) || Math.abs(total) > MAX_YEN)
    return { changes: null, issue: "合計を整数の金額で入力してください。" };
  if (original.payer.kind === "UNKNOWN")
    return { changes: null, issue: "支払元が未確認の会計は訂正できません。" };
  const newPayer =
    total !== 0 && values.payer !== payerValue(original.payer)
      ? values.payer === "shared"
        ? ({ kind: "SHARED" } as const)
        : values.payer.startsWith("member:")
          ? ({ kind: "MEMBER", memberId: values.payer.slice("member:".length) } as const)
          : null
      : undefined;
  if (newPayer === null) return { changes: null, issue: "支払元を選んでください。" };

  const weights =
    total !== 0 && values.weights
      ? Object.entries(values.weights).map(([memberId, raw]) => ({ memberId, weight: Number(raw) }))
      : undefined;
  if (weights && (!validWeights(weights) || !weights.some(({ weight }) => weight > 0)))
    return { changes: null, issue: "少なくとも1人の負担割合を1以上にしてください。" };
  const newWeights =
    weights && (!original.weights || !sameWeights(original.weights, weights))
      ? weights.filter(({ weight }) => weight > 0)
      : undefined;
  return {
    changes:
      total !== original.totalYen || newPayer || newWeights
        ? {
            replacementTotalYen: total,
            ...(newPayer && { payer: newPayer }),
            ...(newWeights && { memberAllocations: newWeights }),
          }
        : null,
  };
}
