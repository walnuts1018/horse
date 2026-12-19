import type {
  CorrectionDetailPatch,
  EditableCorrectionBaseline,
} from "../api/correct-recorded-purchase";

import { formatTokyoDateTimeLocal, MAX_YEN, parseTokyoDateTimeLocal } from "../../../shared/lib";
import {
  correctionWeightMax,
  type RecordedPayer,
  payerValue,
} from "./recorded-purchase-correction";

type ItemDraft = {
  name?: string;
  categoryId?: string;
  amount?: string;
  weights?: Record<string, string>;
};
export type DetailDraft = {
  merchant?: string;
  payer?: string;
  day?: string;
  time?: string;
  items?: Record<string, ItemDraft>;
  allWeights?: Record<string, string>;
};

export function recordedDateFields(original: {
  occurredAt: string;
  datePrecision?: string | null;
}) {
  const [day = "", clock = ""] = formatTokyoDateTimeLocal(original.occurredAt).split("T");
  if (!clock || original.datePrecision === "DATE_ONLY") return { day, time: "", fraction: "" };
  // 日付だけを訂正しても記録済みの時刻の精度を落とさないよう、入力に出さない小数秒も保持する。
  const seconds = String(new Date(original.occurredAt).getUTCSeconds()).padStart(2, "0");
  const fraction = original.occurredAt.match(/:\d{2}(\.\d+)(?:Z|[+-]\d{2}:\d{2})$/)?.[1] ?? "";
  return { day, time: seconds === "00" ? clock : clock + ":" + seconds, fraction };
}

function compareRatio(a: ReadonlyMap<string, number>, b: ReadonlyMap<string, number>) {
  if (a.size !== b.size) return false;
  const first = a.entries().next().value;
  if (!first) return true;
  const other = b.get(first[0]);
  if (other === undefined) return false;
  return [...a].every(([id, weight]) => {
    const next = b.get(id);
    return next !== undefined && BigInt(weight) * BigInt(other) === BigInt(next) * BigInt(first[1]);
  });
}

function allocationWeights(values: Record<string, string>) {
  const weights = new Map<string, number>();
  for (const [id, value] of Object.entries(values)) {
    const weight = Number(value);
    if (!value.trim() || !Number.isInteger(weight) || weight < 0 || weight > correctionWeightMax) {
      return { issue: "負担割合は0以上の整数で入力してください。" } as const;
    }
    if (weight > 0) weights.set(id, weight);
  }
  if (weights.size === 0)
    return { issue: "少なくとも1人の負担割合を1以上にしてください。" } as const;
  return {
    weights,
    rows: [...weights].map(([memberId, weight]) => ({ memberId, weight })),
  } as const;
}

function originalWeights(item: EditableCorrectionBaseline["items"][number]) {
  return new Map(
    item.memberAllocations
      .filter(({ weight }) => weight > 0)
      .map(({ memberId, weight }) => [memberId, weight]),
  );
}

function canonicalClock(clock: string) {
  return clock.length === 5 ? clock + ":00" : clock;
}

function sameClock(left: string, right: string) {
  return canonicalClock(left) === canonicalClock(right);
}

export function correctionDetailChanges(
  baseline: EditableCorrectionBaseline,
  payer: RecordedPayer,
  draft: DetailDraft,
): { patch: CorrectionDetailPatch | null; issue?: string } {
  const patch: CorrectionDetailPatch = {};
  const merchant = draft.merchant?.trim();
  if (merchant !== undefined && merchant !== baseline.merchant) patch.merchant = merchant;
  if (draft.payer !== undefined && draft.payer !== payerValue(payer)) {
    if (draft.payer === "shared") patch.payer = { kind: "SHARED" };
    else if (draft.payer.startsWith("member:") && draft.payer.length > 7) {
      patch.payer = { kind: "MEMBER", memberId: draft.payer.slice(7) };
    } else return { patch: null, issue: "支払元を選んでください。" };
  }

  const originalDate = recordedDateFields(baseline);
  const day = draft.day ?? originalDate.day;
  const time = draft.time ?? originalDate.time;
  const timeUnchanged = sameClock(time, originalDate.time);
  if (day !== originalDate.day || !timeUnchanged) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) return { patch: null, issue: "日付を入力してください。" };
    if (!time) patch.occurredOn = day;
    else {
      const clock = canonicalClock(time);
      const local = day + "T" + clock;
      if (!parseTokyoDateTimeLocal(local))
        return { patch: null, issue: "時刻を確認してください。" };
      patch.occurredAt = local + (timeUnchanged ? originalDate.fraction : "") + "+09:00";
    }
  }

  if (draft.allWeights) {
    const allocation = allocationWeights(draft.allWeights);
    if ("issue" in allocation) return { patch: null, issue: allocation.issue };
    if (!baseline.items.every((item) => compareRatio(originalWeights(item), allocation.weights))) {
      patch.allMemberAllocations = allocation.rows;
    }
  }
  const changedItems: NonNullable<CorrectionDetailPatch["items"]> = [];
  for (const original of baseline.items) {
    const edit = draft.items?.[original.id];
    if (!edit) continue;
    const next: NonNullable<CorrectionDetailPatch["items"]>[number] = { id: original.id };
    const name = edit.name?.trim();
    if (name === "") return { patch: null, issue: "品目の名前を入力してください。" };
    if (name !== undefined && name !== original.name) next.name = name;
    if (edit.categoryId !== undefined && (edit.categoryId || null) !== original.categoryId) {
      next.categoryId = edit.categoryId || null;
    }
    if (edit.amount !== undefined) {
      const amount = Number(edit.amount);
      if (!edit.amount.trim() || !Number.isSafeInteger(amount) || Math.abs(amount) > MAX_YEN) {
        return { patch: null, issue: "品目の金額を整数で入力してください。" };
      }
      if (amount !== original.amountYen) next.amountYen = amount;
    }
    if (edit.weights !== undefined && !draft.allWeights) {
      const allocation = allocationWeights(edit.weights);
      if ("issue" in allocation) return { patch: null, issue: allocation.issue };
      if (!compareRatio(originalWeights(original), allocation.weights)) {
        next.memberAllocations = allocation.rows;
      }
    }
    if (Object.keys(next).length > 1) changedItems.push(next);
  }
  if (changedItems.length) patch.items = changedItems;
  return { patch: Object.keys(patch).length > 0 ? patch : null };
}
