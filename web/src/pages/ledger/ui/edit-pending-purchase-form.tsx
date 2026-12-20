import { useId, useRef, useState, type SubmitEvent } from "react";

import type { RecordedMeasure } from "../api/correct-recorded-purchase";

import { categoryOptions } from "../../../entities/household";
import {
  makeIdempotencyKey,
  type Household,
  type Purchase,
  type PurchaseItem,
} from "../../../shared/api";
import { errorMessage, formatYen, parseTokyoDateTimeLocal } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { editPendingPurchase, type EditPendingPurchaseInput } from "../api/edit-pending-purchase";
import {
  parsePurchaseMeasureFields,
  recordedDateFields,
  recordedMeasureFields,
  type MeasureDraft,
} from "../model/detail-correction";
import { createLedgerItemDraft } from "../model/ledger-item-autosave";
import { previewMemberBurdens } from "../model/preview-member-burdens";
import { PurchaseMeasureFields } from "./purchase-measure-fields";

type Row = {
  key: string;
  original?: PurchaseItem;
  name: string;
  amount: string;
  categoryId: string;
  measure: MeasureDraft;
  weights: Record<string, string>;
};

function rowFromItem(item: PurchaseItem): Row {
  const draft = createLedgerItemDraft(item);
  return {
    key: item.id,
    original: item,
    name: draft.name,
    amount: draft.amountYen,
    categoryId: draft.categoryId,
    measure: {
      quantity: draft.quantity,
      unit: draft.quantityUnit,
      printedPrice: draft.printedUnitPriceYen,
      printedBasis: draft.printedBasisQuantity,
      printedUnit: draft.printedUnitPriceUnit,
    },
    weights: Object.fromEntries(
      (item.memberAllocations ?? []).map(({ memberId, weight }) => [memberId, String(weight)]),
    ),
  };
}

function normalizeBurden(row: Row, activeMemberIds: ReadonlySet<string>) {
  const weights = Object.entries(row.weights).flatMap(([memberId, value]) => {
    const weight = Number(value);
    return Number.isSafeInteger(weight) && weight > 0 && weight <= 2_147_483_647
      ? [{ memberId, weight }]
      : [];
  });
  const originalWeights = row.original?.memberAllocations ?? [];
  const unchanged =
    weights.length === originalWeights.length &&
    originalWeights.every(({ memberId, weight }) => Number(row.weights[memberId]) === weight);
  const allocation = unchanged
    ? weights
    : weights.filter(({ memberId }) => activeMemberIds.has(memberId));
  const hasFormerMembers = originalWeights.some(({ memberId }) => !activeMemberIds.has(memberId));
  return {
    memberAllocations: unchanged ? undefined : allocation,
    preview: previewMemberBurdens(
      row.amount,
      Object.fromEntries(allocation.map(({ memberId, weight }) => [memberId, String(weight)])),
    ),
    hasFormerMembers,
    needsActiveAllocation: hasFormerMembers && !unchanged && allocation.length === 0,
  };
}

function graphqlMeasure(value: RecordedMeasure) {
  return {
    numerator: String(value.numerator),
    denominator: String(value.denominator),
    unit: value.unit,
  };
}

function rowInput(
  row: Row,
  memberAllocations: ReturnType<typeof normalizeBurden>["memberAllocations"],
): EditPendingPurchaseInput["items"][number] {
  const item = row.original;
  const { quantity, printed_unit_price: printedPrice } = parsePurchaseMeasureFields(row.measure);
  return {
    id: item?.id,
    value: {
      name: row.name.trim(),
      amountYen: Number(row.amount),
      categoryId: row.categoryId || undefined,
      productVariantId: item?.productVariantId,
      quantity: quantity ? graphqlMeasure(quantity) : null,
      printedUnitPrice: printedPrice
        ? { amountYen: printedPrice.amount_yen, basis: graphqlMeasure(printedPrice.basis) }
        : null,
      memberAllocations,
    },
  };
}

export function EditPendingPurchaseForm({
  household,
  purchase,
  linkedItems,
  onDirty,
  onCancel,
  onSaved,
}: {
  household: Household;
  purchase: Purchase;
  linkedItems: Set<string>;
  onDirty: () => void;
  onCancel: () => void;
  onSaved: () => Promise<void> | void;
}) {
  const formId = useId();
  const [merchant, setMerchant] = useState(purchase.merchant);
  const [original] = useState(() => ({
    ...recordedDateFields(purchase),
    occurredAt: purchase.occurredAt,
    payerId: purchase.payer?.kind === "SHARED" ? "shared" : (purchase.payer?.memberId ?? ""),
  }));
  const [day, setDay] = useState(original.day);
  const [time, setTime] = useState(original.time);
  const [payerId, setPayerId] = useState(original.payerId);
  const formerPayer =
    original.payerId !== "" &&
    original.payerId !== "shared" &&
    !household.members.some(({ id }) => id === original.payerId);
  const [rows, setRows] = useState(() => purchase.items.map(rowFromItem));
  const [expectedRevision] = useState(purchase.revision);
  const [pending, setPending] = useState(false);
  const activeMemberIds = new Set(household.members.map(({ id }) => id));
  const edits = rows.map((row) => ({ row, burden: normalizeBurden(row, activeMemberIds) }));
  const [error, setError] = useState("");
  const saving = useRef(false);
  const lastAttempt = useRef<{ payload: string; key: string }>(null);
  const updateRow = (key: string, patch: Partial<Row>) => {
    setRows((current) => current.map((row) => (row.key === key ? { ...row, ...patch } : row)));
  };
  const save = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saving.current) return;
    setError("");
    const clock = time.length === 5 ? `${time}:00` : time || "00:00:00";
    const timeUnchanged =
      clock === (original.time.length === 5 ? `${original.time}:00` : original.time) ||
      (!time && !original.time);
    const local = `${day}T${clock}`;
    const parsedDate = day ? parseTokyoDateTimeLocal(local) : null;
    if (!parsedDate) {
      setError("購入日時を確認してください。");
      return;
    }
    if (edits.some(({ burden }) => burden.needsActiveAllocation)) {
      setError("在籍中のメンバーの負担割合を入力してください。");
      return;
    }
    let items: EditPendingPurchaseInput["items"];
    try {
      items = edits.map(({ row, burden }) => rowInput(row, burden.memberAllocations));
    } catch (cause) {
      setError(errorMessage(cause));
      return;
    }
    const payload: Omit<EditPendingPurchaseInput, "idempotencyKey"> = {
      householdId: household.id,
      purchaseId: purchase.id,
      expectedRevision,
      occurredAt:
        day === original.day && timeUnchanged
          ? original.occurredAt
          : `${local}${timeUnchanged && time ? original.fraction : ""}+09:00`,
      datePrecision: time ? "DATE_TIME" : "DATE_ONLY",
      merchant,
      recording: {
        payer:
          payerId === original.payerId
            ? undefined
            : payerId === "shared"
              ? { kind: "SHARED" }
              : payerId
                ? { kind: "MEMBER", memberId: payerId }
                : { kind: "UNKNOWN" },
      },
      items,
    };
    const serialized = JSON.stringify(payload);
    if (lastAttempt.current?.payload !== serialized) {
      lastAttempt.current = { payload: serialized, key: makeIdempotencyKey() };
    }
    saving.current = true;
    setPending(true);
    try {
      await editPendingPurchase({ ...payload, idempotencyKey: lastAttempt.current.key });
      await onSaved();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      saving.current = false;
      setPending(false);
    }
  };
  return (
    <form className="panel ledger-evidence-panel" onSubmit={save} onInput={onDirty}>
      <div className="purchase-review-buttons">
        <label>
          店名
          <input
            value={merchant}
            maxLength={240}
            onChange={(event) => setMerchant(event.currentTarget.value)}
          />
        </label>
        <label>
          購入日
          <input
            type="date"
            value={day}
            required
            onChange={(event) => setDay(event.currentTarget.value)}
          />
        </label>
        <label>
          購入時刻（任意）
          <input
            type="time"
            step={1}
            value={time}
            onChange={(event) => setTime(event.currentTarget.value)}
          />
        </label>
        <label>
          支払元
          <select
            aria-label="支払元"
            value={payerId}
            onChange={(event) => setPayerId(event.currentTarget.value)}
          >
            <option value="">未確認</option>
            {formerPayer && <option value={original.payerId}>登録時の支払者（退会済み）</option>}
            {household.members.map((member) => (
              <option key={member.id} value={member.id}>
                {member.displayName}
              </option>
            ))}
            <option value="shared">共用</option>
          </select>
        </label>
      </div>
      <div className="purchase-edit-items">
        {edits.map(({ row, burden }, index) => {
          const formerBurdenYen = [...burden.preview].reduce(
            (total, [memberId, amount]) => (activeMemberIds.has(memberId) ? total : total + amount),
            0,
          );
          return (
            <fieldset className="expanded-item-editor" key={row.key}>
              <legend>品目 {index + 1}</legend>
              <label>
                品名
                <input
                  required
                  value={row.name}
                  maxLength={240}
                  onChange={(event) => updateRow(row.key, { name: event.currentTarget.value })}
                />
              </label>
              <label>
                金額
                <input
                  required
                  type="number"
                  inputMode="numeric"
                  min={-1_000_000_000_000}
                  max={1_000_000_000_000}
                  step={1}
                  value={row.amount}
                  onChange={(event) => updateRow(row.key, { amount: event.currentTarget.value })}
                />
              </label>
              <label>
                カテゴリ
                <select
                  value={row.categoryId}
                  onChange={(event) =>
                    updateRow(row.key, { categoryId: event.currentTarget.value })
                  }
                >
                  <option value="">未分類</option>
                  {categoryOptions(household.categories)
                    .filter((category) => !category.archived || category.id === row.categoryId)
                    .map((category) => (
                      <option key={category.id} value={category.id}>
                        {category.label}
                      </option>
                    ))}
                </select>
              </label>
              <details>
                <summary>数量・印字単価</summary>
                <PurchaseMeasureFields
                  label={row.name.trim() || "品目"}
                  value={row.measure}
                  onChange={(measure) => updateRow(row.key, { measure })}
                />
              </details>
              <details>
                <summary>負担割合</summary>
                {household.members.map((member) => {
                  const weightId = `${formId}-${row.key}-weight-${member.id}`;
                  const previewId = `${weightId}-preview`;
                  const amount = burden.preview.get(member.id);
                  return (
                    <div key={member.id}>
                      <div className="review-item-line">
                        <label htmlFor={weightId}>{member.displayName}</label>
                        {amount !== undefined && (
                          <output id={previewId} htmlFor={weightId}>
                            {formatYen(amount)}
                          </output>
                        )}
                      </div>
                      <input
                        id={weightId}
                        aria-describedby={amount === undefined ? undefined : previewId}
                        type="number"
                        inputMode="numeric"
                        min={0}
                        max={2_147_483_647}
                        step={1}
                        value={row.weights[member.id] ?? ""}
                        onChange={(event) =>
                          updateRow(row.key, {
                            weights: { ...row.weights, [member.id]: event.currentTarget.value },
                          })
                        }
                      />
                    </div>
                  );
                })}
                {burden.hasFormerMembers && (
                  <div className="review-item-line">
                    <span>退会済みのメンバー</span>
                    <output>{formatYen(formerBurdenYen)}</output>
                  </div>
                )}
              </details>
              {rows.length > 1 && !linkedItems.has(row.key) && (
                <button
                  className="text-button"
                  type="button"
                  onClick={() => {
                    onDirty();
                    setRows((current) => current.filter(({ key }) => key !== row.key));
                  }}
                >
                  品目を削除
                </button>
              )}
            </fieldset>
          );
        })}
      </div>
      {error && <InlineError message={error} />}
      <div className="purchase-review-buttons">
        <button
          className="button button-soft"
          type="button"
          disabled={pending}
          onClick={() => {
            onDirty();
            setRows((current) => [
              ...current,
              {
                key: crypto.randomUUID(),
                name: "",
                amount: "",
                categoryId: "",
                measure: recordedMeasureFields({}),
                weights: {},
              },
            ]);
          }}
        >
          品目を追加
        </button>
        <button className="button button-soft" type="button" disabled={pending} onClick={onCancel}>
          キャンセル
        </button>
        <button
          className="button button-primary"
          type="submit"
          disabled={pending || purchase.revision !== expectedRevision}
        >
          変更を保存
        </button>
      </div>
    </form>
  );
}
