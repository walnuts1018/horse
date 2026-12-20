import type {
  Household,
  Purchase,
  PurchaseMemberWeight,
  PurchaseRecordingInput,
} from "../../../shared/api";
import type { PurchaseDraft } from "../../../shared/lib";

import { purchaseMerchantKey } from "./recent-purchase-by-merchant";

export const maxMemberWeight = 2_147_483_647;

export function positiveMemberWeights(
  allocations: PurchaseMemberWeight[] | undefined,
): PurchaseMemberWeight[] | undefined {
  const positive = allocations?.filter(({ weight }) => weight > 0);
  return positive?.length ? positive : undefined;
}

export function restorePurchaseRecording(draft: PurchaseDraft): PurchaseRecordingInput | undefined {
  if (draft.recording) return draft.recording;
  const legacyPayments =
    draft.paymentAccountId ||
    draft.paymentAllocations?.some(({ paymentAccountId }) => paymentAccountId) ||
    draft.paymentAmountManuallyEdited ||
    (draft.paymentAllocations && draft.paymentAllocations.length > 1);
  return legacyPayments || draft.items.some(({ allocations }) => allocations.length)
    ? undefined
    : {};
}

export function latestPurchaseDefaults(
  history: readonly Purchase[],
  merchant: string,
  members: Household["members"],
) {
  const key = purchaseMerchantKey(merchant);
  if (!key) return undefined;
  const purchase = history.find((entry) => purchaseMerchantKey(entry.merchant) === key);
  if (!purchase) return undefined;
  const memberIds = new Set(members.map(({ id }) => id));
  const candidate = purchase.payer;
  const payer =
    candidate?.kind === "SHARED"
      ? { kind: candidate.kind }
      : candidate?.kind === "MEMBER" && candidate.memberId && memberIds.has(candidate.memberId)
        ? { kind: candidate.kind, memberId: candidate.memberId }
        : undefined;
  const readWeights = (item: Purchase["items"][number]) =>
    item.memberAllocations
      ?.filter(({ memberId, weight }) => memberIds.has(memberId) && weight > 0)
      .map(({ memberId, weight }) => ({ memberId, weight }))
      // ES2022向けのため、新しく作った配列を並べ替える。
      // oxlint-disable-next-line unicorn/no-array-sort
      .sort((a, b) => (a.memberId < b.memberId ? -1 : Number(a.memberId !== b.memberId)));
  const first = purchase.items[0];
  const firstWeights = first && readWeights(first);
  const weights =
    firstWeights?.length &&
    purchase.items.every(
      (item) => JSON.stringify(readWeights(item)) === JSON.stringify(firstWeights),
    )
      ? firstWeights
      : undefined;
  return { purchase, payer, weights };
}

function memberTieKey(id: string) {
  if (/^[0-9a-f-]{36}$/i.test(id)) return id.replaceAll("-", "").toLowerCase();
  try {
    const raw = atob(id.replaceAll("-", "+").replaceAll("_", "/"));
    if (raw.startsWith("Member:") && raw.length === 23)
      return Array.from(raw.slice(7), (byte) =>
        byte.charCodeAt(0).toString(16).padStart(2, "0"),
      ).join("");
  } catch {
    return id;
  }
  return id;
}

export function splitPurchaseMemberYen(
  amount: number,
  allocations: readonly PurchaseMemberWeight[] | undefined,
): Map<string, number> {
  if (!Number.isSafeInteger(amount)) return new Map();
  const weights = allocations?.filter(({ weight }) => weight > 0) ?? [];
  if (!weights.length) return new Map();
  const magnitude = BigInt(Math.abs(amount));
  const totalWeight = weights.reduce((sum, { weight }) => sum + BigInt(weight), 0n);
  const shares = weights.map(({ memberId, weight }) => {
    const numerator = magnitude * BigInt(weight);
    return { memberId, yen: numerator / totalWeight, remainder: numerator % totalWeight };
  });
  shares.sort((a, b) => {
    if (a.remainder !== b.remainder) return a.remainder > b.remainder ? -1 : 1;
    const keyA = memberTieKey(a.memberId);
    const keyB = memberTieKey(b.memberId);
    return keyA < keyB ? -1 : Number(keyA !== keyB);
  });
  const leftover = Number(magnitude - shares.reduce((sum, entry) => sum + entry.yen, 0n));
  return new Map(
    shares.map(({ memberId, yen }, index) => [
      memberId,
      (Number(yen) + Number(index < leftover)) * (amount < 0 ? -1 : 1),
    ]),
  );
}

export function sumPurchaseMemberYen(
  amounts: readonly number[],
  allocations: readonly PurchaseMemberWeight[] | undefined,
  itemOverrides?: readonly (readonly PurchaseMemberWeight[] | undefined)[],
): Map<string, number> {
  const shares = new Map<string, number>();
  for (const [index, amount] of amounts.entries()) {
    const override = itemOverrides?.[index];
    for (const [memberId, yen] of splitPurchaseMemberYen(
      amount,
      override?.length ? override : allocations,
    ))
      shares.set(memberId, (shares.get(memberId) ?? 0) + yen);
  }
  return shares;
}

const weightDivisor = (a: number, b: number): number => (b ? weightDivisor(b, a % b) : a);

export function previewPurchaseMemberWeights(
  amounts: readonly number[],
  targets: readonly { memberId: string; yen: number }[],
) {
  const total = amounts.reduce((sum, amount) => sum + amount, 0);
  const targetTotal = targets.reduce((sum, { yen }) => sum + yen, 0);
  if (
    !Number.isSafeInteger(total) ||
    !total ||
    targetTotal !== Math.abs(total) ||
    !targets.every(({ yen }) => Number.isSafeInteger(yen) && yen >= 0)
  )
    return undefined;

  const scale = targets.reduce((divisor, { yen }) => weightDivisor(divisor, yen), 0);
  const weights = targets.flatMap(({ memberId, yen }) =>
    yen ? [{ memberId, weight: yen / scale }] : [],
  );
  if (weights.some(({ weight }) => weight > maxMemberWeight)) return undefined;

  // 保存時は品目ごとに端数を配るため、会計合計から作った比率と指定額が一致するか確認する。
  const shares = sumPurchaseMemberYen(amounts, weights);
  const exact = targets.every(
    ({ memberId, yen }) => (shares.get(memberId) ?? 0) === Math.sign(total) * yen,
  );
  return { weights, shares, exact };
}
