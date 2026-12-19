import { useRef, useState, type SubmitEvent } from "react";

import {
  makeIdempotencyKey,
  type Household,
  type Purchase,
  type PurchaseItem,
} from "../../../shared/api";
import { errorMessage, formatYen, parseTokyoDateTimeLocal } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { editPendingPurchase, type EditPendingPurchaseInput } from "../api/edit-pending-purchase";
import { recordedDateFields } from "../model/detail-correction";
import { previewMemberBurdens } from "../model/preview-member-burdens";

type Row = {
  key: string;
  original?: PurchaseItem;
  name: string;
  amount: string;
  categoryId: string;
  weights: Record<string, string>;
};

function rowFromItem(item: PurchaseItem): Row {
  return {
    key: item.id,
    original: item,
    name: item.name,
    amount: String(item.amountYen),
    categoryId: item.categoryId ?? "",
    weights: Object.fromEntries(
      (item.memberAllocations ?? []).map(({ memberId, weight }) => [memberId, String(weight)]),
    ),
  };
}

function rowInput(row: Row): EditPendingPurchaseInput["items"][number] {
  const item = row.original;
  const quantity =
    item?.quantityNumerator && item.quantityDenominator && item.quantityUnit
      ? {
          numerator: item.quantityNumerator,
          denominator: item.quantityDenominator,
          unit: item.quantityUnit,
        }
      : undefined;
  const printedUnitPrice =
    item?.printedUnitPriceYen !== null &&
    item?.printedUnitPriceYen !== undefined &&
    item.printedUnitPriceQuantityNumerator &&
    item.printedUnitPriceQuantityDenominator &&
    item.printedUnitPriceUnit
      ? {
          amountYen: item.printedUnitPriceYen,
          basis: {
            numerator: item.printedUnitPriceQuantityNumerator,
            denominator: item.printedUnitPriceQuantityDenominator,
            unit: item.printedUnitPriceUnit,
          },
        }
      : undefined;
  return {
    id: item?.id,
    value: {
      name: row.name.trim(),
      amountYen: Number(row.amount),
      categoryId: row.categoryId || undefined,
      productVariantId: item?.productVariantId,
      quantity,
      printedUnitPrice,
      memberAllocations: Object.entries(row.weights).flatMap(([memberId, value]) => {
        const weight = Number(value);
        return weight > 0 ? [{ memberId, weight }] : [];
      }),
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
  const [merchant, setMerchant] = useState(purchase.merchant);
  const [original] = useState(() => ({
    ...recordedDateFields(purchase),
    occurredAt: purchase.occurredAt,
  }));
  const [day, setDay] = useState(original.day);
  const [time, setTime] = useState(original.time);
  const [payerId, setPayerId] = useState(
    purchase.payer?.kind === "SHARED" ? "shared" : (purchase.payer?.memberId ?? ""),
  );
  const [rows, setRows] = useState(() => purchase.items.map(rowFromItem));
  const [expectedRevision] = useState(purchase.revision);
  const [pending, setPending] = useState(false);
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
          payerId === "shared"
            ? { kind: "SHARED" }
            : payerId
              ? { kind: "MEMBER", memberId: payerId }
              : { kind: "UNKNOWN" },
      },
      items: rows.map(rowInput),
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
        {rows.map((row, index) => {
          const burdens = previewMemberBurdens(row.amount, row.weights);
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
                  {household.categories
                    .filter((category) => !category.archived || category.id === row.categoryId)
                    .map((category) => (
                      <option key={category.id} value={category.id}>
                        {category.name}
                      </option>
                    ))}
                </select>
              </label>
              <details>
                <summary>負担割合</summary>
                {household.members.map((member) => (
                  <label key={member.id}>
                    {member.displayName}
                    {burdens.has(member.id) && <output>{formatYen(burdens.get(member.id))}</output>}
                    <input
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
                  </label>
                ))}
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
              { key: crypto.randomUUID(), name: "", amount: "", categoryId: "", weights: {} },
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
