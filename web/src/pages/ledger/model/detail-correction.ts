import type {
  CorrectionDetailPatch,
  EditableCorrectionBaseline,
  ItemMetadataDraft,
  RecordedItemReplacement,
  RecordedMeasure,
  RecordedUnitPrice,
} from "../api/correct-recorded-purchase";

import {
  errorMessage,
  formatQuantity,
  formatYen,
  formatTokyoDateTimeLocal,
  MAX_YEN,
  parseNonNegativeYen,
  parseQuantity,
  parseTokyoDateTimeLocal,
} from "../../../shared/lib";
import {
  correctionWeightMax,
  type RecordedPayer,
  payerValue,
} from "./recorded-purchase-correction";

export type MeasureDraft = {
  quantity: string;
  unit: string;
  printedPrice: string;
  printedBasis: string;
  printedUnit: string;
};

type ItemDraft = {
  measure?: MeasureDraft;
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
  additions?: Array<{ key: string; item: ItemDraft }>;
};

function displayRecordedMeasure(measure?: RecordedMeasure | null) {
  return measure ? formatQuantity(String(measure.numerator), String(measure.denominator)) : "";
}

export function recordedMeasureFields(
  item: Pick<EditableCorrectionBaseline["items"][number], "quantity" | "printedUnitPrice">,
): MeasureDraft {
  const { quantity, printedUnitPrice: price } = item;
  return {
    quantity: displayRecordedMeasure(quantity),
    unit: quantity?.unit ?? "",
    printedPrice: price ? String(price.amount_yen) : "",
    printedBasis: displayRecordedMeasure(price?.basis),
    printedUnit: price?.basis.unit ?? "",
  };
}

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

export function displayMeasureFields(value: MeasureDraft) {
  const quantity = value.quantity ? [value.quantity, value.unit].filter(Boolean).join(" ") : "";
  const price = value.printedPrice
    ? formatYen(Number(value.printedPrice)) +
      " / " +
      [value.printedBasis, value.printedUnit].filter(Boolean).join(" ")
    : "";
  return [quantity, price].filter(Boolean).join(" · ") || "未登録";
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

function metadataChange(
  original: EditableCorrectionBaseline["items"][number],
  edit: ItemDraft,
  allowCategory: boolean,
): ItemMetadataDraft {
  const change: ItemMetadataDraft = { id: original.id };
  const name = edit.name?.trim();
  if (name !== undefined && name !== original.name) change.name = name;
  if (
    allowCategory &&
    edit.categoryId !== undefined &&
    (edit.categoryId || null) !== original.categoryId
  ) {
    change.categoryId = edit.categoryId || null;
  }
  return change;
}

export function correctionItemMetadataChanges(
  baseline: EditableCorrectionBaseline,
  draft: DetailDraft,
): { patch: CorrectionDetailPatch | null; issue?: string } {
  const items: ItemMetadataDraft[] = [];
  for (const line of baseline.items) {
    const edit = draft.items?.[line.id];
    if (!edit || line.cancelled) continue;
    const change = metadataChange(line, edit, baseline.canCancelItems === true);
    if (change.name === "") return { patch: null, issue: "品目の名前を入力してください。" };
    if (change.name !== undefined || change.categoryId !== undefined) items.push(change);
  }
  return { patch: items.length > 0 ? { itemMetadata: items } : null };
}

export function correctedPurchaseDate(
  baseline: Parameters<typeof recordedDateFields>[0],
  draft: Pick<DetailDraft, "day" | "time">,
): Pick<CorrectionDetailPatch, "occurredOn" | "occurredAt"> | { issue: string } {
  const original = recordedDateFields(baseline);
  const day = draft.day ?? original.day;
  const time = draft.time ?? original.time;
  const timeUnchanged = sameClock(time, original.time);
  if (day === original.day && timeUnchanged) return {};
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) return { issue: "日付を入力してください。" };
  const local = day + "T" + (canonicalClock(time) || "00:00:00");
  if (!parseTokyoDateTimeLocal(local)) return { issue: "購入日時を確認してください。" };
  if (!time) return { occurredOn: day };
  return { occurredAt: local + (timeUnchanged ? original.fraction : "") + "+09:00" };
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

  const dateEdit = correctedPurchaseDate(baseline, draft);
  if ("issue" in dateEdit) return { patch: null, issue: dateEdit.issue };
  Object.assign(patch, dateEdit);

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
    const next: NonNullable<CorrectionDetailPatch["items"]>[number] = metadataChange(
      original,
      edit,
      true,
    );
    if (next.name === "") return { patch: null, issue: "品目の名前を入力してください。" };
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
  try {
    const replacement = itemReplacement(baseline, payer, draft, patch);
    if (replacement) patch.itemReplacement = replacement;
  } catch (reason) {
    return { patch: null, issue: errorMessage(reason) };
  }
  return { patch: Object.keys(patch).length > 0 ? patch : null };
}

function parseRecordedMeasure(quantity: string, unit: string): RecordedMeasure | null {
  const value = parseQuantity(quantity, unit);
  return value
    ? {
        numerator: Number(value.numerator),
        denominator: Number(value.denominator),
        unit: value.unit,
      }
    : null;
}

export function parsePurchaseMeasureFields(values: MeasureDraft) {
  const quantity = parseRecordedMeasure(values.quantity, values.unit);
  const basis = parseRecordedMeasure(values.printedBasis, values.printedUnit);
  const amount = values.printedPrice.trim() ? parseNonNegativeYen(values.printedPrice) : null;
  const price: RecordedUnitPrice | null =
    basis && amount !== null ? { amount_yen: amount, basis } : null;
  if (!price && (basis || values.printedPrice.trim())) {
    throw new Error("印字単価、基準量、単位を確認してください。");
  }
  return { quantity, printed_unit_price: price };
}

const measureChanged = (left?: RecordedMeasure | null, right?: RecordedMeasure | null) =>
  left?.numerator !== right?.numerator ||
  left?.denominator !== right?.denominator ||
  left?.unit !== right?.unit;

function serializeReplacementWeights(rows: readonly { memberId: string; weight: number }[]) {
  return rows
    .filter(({ weight }) => weight > 0)
    .map(({ memberId, weight }) => ({ member_id: memberId, weight }));
}

function itemReplacement(
  baseline: EditableCorrectionBaseline,
  payer: RecordedPayer,
  draft: DetailDraft,
  patch: CorrectionDetailPatch,
): RecordedItemReplacement | null {
  const measures = new Map(
    baseline.items.flatMap((item) => {
      const edit = draft.items?.[item.id]?.measure;
      if (!edit) return [];
      const change = parsePurchaseMeasureFields(edit);
      const quantityChanged = measureChanged(item.quantity, change.quantity);
      const priceChanged =
        item.printedUnitPrice?.amount_yen !== change.printed_unit_price?.amount_yen ||
        measureChanged(item.printedUnitPrice?.basis, change.printed_unit_price?.basis);
      if (!quantityChanged && !priceChanged) return [];
      return [
        [
          item.id,
          {
            ...(quantityChanged ? { quantity: change.quantity } : {}),
            ...(priceChanged ? { printed_unit_price: change.printed_unit_price } : {}),
          },
        ] as const,
      ];
    }),
  );
  const additions = draft.additions ?? [];
  if (!additions.length && !measures.size) return null;
  if (baseline.items.length + additions.length > 100) {
    throw new Error("品目は100件まで入力できます。");
  }
  if (draft.day && draft.day !== recordedDateFields(baseline).day) {
    throw new Error("品目を訂正したあとに日付を変更してください。");
  }
  const nextPayer = patch.payer ?? payer;
  if (nextPayer.kind === "UNKNOWN") throw new Error("支払元を選んでください。");
  if (baseline.items.some((item) => !item.memberAllocations.length)) {
    throw new Error("登録済みの品目の負担を確認してから、品目を訂正してください。");
  }
  const all = draft.allWeights ? allocationWeights(draft.allWeights) : undefined;
  if (all && "issue" in all) throw new Error(all.issue);
  const edits = new Map(patch.items?.map((row) => [row.id, row]));
  const items: RecordedItemReplacement["items"] = baseline.items.map((original) => {
    const edit = edits.get(original.id);
    return {
      item_id: original.id,
      name: edit?.name ?? original.name,
      category_id: edit?.categoryId === undefined ? original.categoryId : edit.categoryId,
      amount_yen: edit?.amountYen ?? original.amountYen,
      ...measures.get(original.id),
      member_allocations: serializeReplacementWeights(
        patch.allMemberAllocations ?? edit?.memberAllocations ?? original.memberAllocations,
      ),
    };
  });
  for (const { item } of additions) {
    const name = item.name?.trim();
    if (!name) throw new Error("追加する品目の名前を入力してください。");
    const amount = Number(item.amount);
    if (!item.amount?.trim() || !Number.isSafeInteger(amount) || Math.abs(amount) > MAX_YEN)
      throw new Error("追加する品目の金額を整数で入力してください。");
    const explicit = item.weights ? allocationWeights(item.weights) : undefined;
    if (explicit && "issue" in explicit) throw new Error(explicit.issue);
    items.push({
      name,
      category_id: item.categoryId || null,
      amount_yen: amount,
      ...(item.measure ? parsePurchaseMeasureFields(item.measure) : {}),
      member_allocations: serializeReplacementWeights(all?.rows ?? explicit?.rows ?? []),
    });
  }
  return {
    merchant: patch.merchant,
    occurred_on: patch.occurredOn,
    occurred_at: patch.occurredAt,
    payer:
      nextPayer.kind === "MEMBER"
        ? { kind: "member", member_id: nextPayer.memberId }
        : { kind: "shared" },
    items,
  };
}
