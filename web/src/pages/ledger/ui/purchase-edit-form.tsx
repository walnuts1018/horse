import type { ReactNode } from "react";

import { Plus, X } from "lucide-react";

import type { Household, Purchase } from "../../../shared/api";
import type { PurchaseDraft } from "../model/purchase-draft";

import { PurchaseTimeInput } from "../../../entities/purchase";
import { formatYen } from "../../../shared/lib";
import { purchaseDraftTotalYen } from "../model/purchase-draft-total";

export function PurchaseEditForm({
  purchase,
  draft,
  itemDrafts,
  accounts,
  onChange,
  onCancel,
  onSave,
  saveState,
  children,
}: {
  purchase: Purchase;
  draft: PurchaseDraft;
  itemDrafts: Record<string, { amountYen: string } | undefined>;
  accounts: Household["accounts"];
  onChange: (draft: PurchaseDraft) => void;
  onCancel: () => void;
  onSave: (purchase: Purchase) => void | Promise<void>;
  saveState: "unsaved" | "saving" | "saved" | "conflict";
  children: ReactNode;
}) {
  const [day = "", time = ""] = draft.occurredAt.split("T");
  const setDateTime = (nextDay: string, nextTime: string) =>
    onChange({
      ...draft,
      occurredAt: nextTime ? `${nextDay}T${nextTime}` : nextDay,
      datePrecision: nextTime ? "DATE_TIME" : "DATE_ONLY",
    });
  const saveStateLabel = {
    unsaved: "未保存の変更があります",
    saving: "保存中",
    saved: "保存済み",
    conflict: "競合があります。最新の記録を確認してください",
  }[saveState];

  const remainingPayment =
    purchaseDraftTotalYen(purchase, itemDrafts) -
    draft.paymentAllocations.reduce((total, payment) => total + Number(payment.amountYen || 0), 0);
  return (
    <form
      className="purchase-edit-form"
      onSubmit={(event) => {
        event.preventDefault();
        void onSave(purchase);
      }}
    >
      <output
        className={`purchase-edit-status purchase-edit-status-${saveState}`}
        aria-live="polite"
      >
        {saveStateLabel}
      </output>
      <label>
        店名
        <input
          value={draft.merchant}
          onChange={(event) => onChange({ ...draft, merchant: event.target.value })}
        />
      </label>
      <label>
        購入日
        <input
          type="date"
          value={day}
          onChange={(event) => setDateTime(event.currentTarget.value, time)}
          required
        />
      </label>
      <PurchaseTimeInput
        label="購入時刻（任意）"
        value={time}
        onChange={(nextTime) => setDateTime(day, nextTime)}
      />
      {children}
      <div className="purchase-edit-payments">
        <b>決済内訳</b>
        {draft.paymentAllocations.map((payment, index) => (
          <div className="purchase-edit-payment-row" key={payment.key}>
            <select
              aria-label={"決済元 " + (index + 1)}
              value={payment.paymentAccountId}
              onChange={(event) =>
                onChange({
                  ...draft,
                  paymentAllocations: draft.paymentAllocations.map((row, rowIndex) =>
                    rowIndex === index ? { ...row, paymentAccountId: event.target.value } : row,
                  ),
                })
              }
            >
              <option value="">決済元を選択</option>
              {accounts.map((account) => (
                <option key={account.id} value={account.id}>
                  {account.name}
                </option>
              ))}
            </select>
            <input
              aria-label={"決済額 " + (index + 1)}
              inputMode="numeric"
              value={payment.amountYen}
              onChange={(event) =>
                onChange({
                  ...draft,
                  paymentAllocations: draft.paymentAllocations.map((row, rowIndex) =>
                    rowIndex === index
                      ? { ...row, amountYen: event.target.value.replace(/\D/g, "") }
                      : row,
                  ),
                })
              }
            />
            <button
              className="row-remove"
              type="button"
              aria-label={"決済元 " + (index + 1) + " を削除"}
              onClick={() =>
                onChange({
                  ...draft,
                  paymentAllocations: draft.paymentAllocations.filter(
                    (_, rowIndex) => rowIndex !== index,
                  ),
                })
              }
            >
              <X size={14} />
            </button>
          </div>
        ))}
        <button
          className="text-button"
          type="button"
          onClick={() =>
            onChange({
              ...draft,
              paymentAllocations: [
                ...draft.paymentAllocations,
                {
                  key: crypto.randomUUID(),
                  paymentAccountId: "",
                  amountYen: remainingPayment > 0 ? String(remainingPayment) : "",
                },
              ],
            })
          }
        >
          <Plus size={14} />
          決済元を追加
        </button>
        <small>差額 {formatYen(remainingPayment)}</small>
      </div>
      <div className="edit-actions">
        <button
          type="button"
          className="button button-soft"
          onClick={onCancel}
          disabled={saveState === "saving"}
        >
          キャンセル
        </button>
        <button
          className="button button-primary"
          type="submit"
          disabled={saveState === "saving" || saveState === "conflict"}
        >
          {saveState === "saving" ? "保存中" : "買い物を保存"}
        </button>
      </div>
    </form>
  );
}
