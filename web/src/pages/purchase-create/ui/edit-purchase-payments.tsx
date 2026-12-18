import { Plus, X } from "lucide-react";
import { useId, useLayoutEffect, useRef } from "react";

import type { Household, Purchase } from "../../../shared/api";
import type { PaymentDraft } from "../model/purchase-payments";

import { orderPaymentAccountsByUsage } from "../model/purchase-defaults";
import { normalizeYenDigits } from "../model/purchase-item-input";
import { RegisterPurchasePaymentAccount } from "./register-purchase-payment-account";

import styles from "./edit-purchase-payments.module.css";

const yen = (amount: number) =>
  new Intl.NumberFormat("ja-JP", {
    style: "currency",
    currency: "JPY",
    maximumFractionDigits: 0,
  }).format(amount);

export function EditPurchasePayments({
  household,
  memberId,
  history,
  rows,
  fieldError,
  autoTotal,
  itemTotal,
  difference,
  onSetAutoTotal,
  onAdd,
  onPatch,
  onRemove,
  onAccountCreated,
}: {
  household: Household;
  memberId: string;
  history: Purchase[];
  rows: PaymentDraft[];
  fieldError: { field: "paymentAccount" | "paymentAmount"; paymentKey: string } | null;
  autoTotal: boolean;
  itemTotal: number;
  difference: number;
  onSetAutoTotal: (enabled: boolean, materializedAmount?: string) => void;
  onAdd: () => string;
  onPatch: (key: string, patch: Partial<PaymentDraft>) => void;
  onRemove: (key: string) => void;
  onAccountCreated: (
    account: Household["accounts"][number],
    pool?: Household["pools"][number],
  ) => void;
}) {
  const id = useId();
  const newPaymentKey = useRef<string | null>(null);
  useLayoutEffect(() => {
    const key = newPaymentKey.current;
    if (!key || !rows.some((row) => row.key === key)) return;
    const method = document.getElementById(`${id}-account-${key}`);
    newPaymentKey.current = null;
    method?.focus();
  }, [id, rows]);
  const accounts = orderPaymentAccountsByUsage(household.accounts, history);
  const split = rows.length > 1;
  const accountFor = (row: PaymentDraft) =>
    accounts.find((account) => account.id === row.paymentAccountId);
  const selected = new Set(rows.map((row) => row.paymentAccountId).filter(Boolean));
  const canSplit = itemTotal > 1 && rows.length < accounts.length && rows.every(accountFor);

  return (
    <section className={`panel ${styles.panel}`} aria-labelledby={id}>
      <h2 id={id}>支払い方法</h2>
      {!accounts.length ? (
        <RegisterPurchasePaymentAccount
          household={household}
          memberId={memberId}
          onCreated={onAccountCreated}
        />
      ) : (
        <div className={styles.list}>
          {rows.map((payment, index) => {
            const isAutoRemainder = split && autoTotal && index === rows.length - 1;
            const remainingAmount =
              itemTotal -
              rows.slice(0, index).reduce((sum, row) => sum + (Number(row.amountYen) || 0), 0);
            const error = fieldError?.paymentKey === payment.key ? fieldError.field : null;
            const errorId = `${id}-${payment.key}-error`;
            return (
              <div className={split ? styles.splitRow : styles.row} key={payment.key}>
                {accounts.length === 1 && !split && accountFor(payment) ? (
                  <span className={styles.singleAccount}>{accountFor(payment)?.name}</span>
                ) : (
                  <select
                    className={styles.account}
                    id={`${id}-account-${payment.key}`}
                    aria-label={`支払い方法 ${index + 1}`}
                    aria-invalid={error === "paymentAccount"}
                    aria-describedby={error === "paymentAccount" ? errorId : undefined}
                    value={accountFor(payment)?.id ?? ""}
                    onChange={(event) =>
                      onPatch(payment.key, { paymentAccountId: event.target.value })
                    }
                  >
                    {!accountFor(payment) && <option value="">支払い方法を選択</option>}
                    {accounts
                      .filter(
                        (account) =>
                          !selected.has(account.id) || payment.paymentAccountId === account.id,
                      )
                      .map((account) => (
                        <option key={account.id} value={account.id}>
                          {account.name}
                        </option>
                      ))}
                  </select>
                )}
                {split && (
                  <>
                    {isAutoRemainder ? (
                      <output className={styles.remainder} aria-label={`決済額 ${index + 1}`}>
                        {yen(Math.max(0, remainingAmount))}
                      </output>
                    ) : (
                      <label className={styles.amount}>
                        <span aria-hidden="true">¥</span>
                        <input
                          aria-label={`決済額 ${index + 1}`}
                          aria-invalid={error === "paymentAmount"}
                          aria-describedby={error === "paymentAmount" ? errorId : undefined}
                          inputMode="numeric"
                          placeholder="金額"
                          value={payment.amountYen}
                          onChange={(event) =>
                            onPatch(payment.key, {
                              amountYen: normalizeYenDigits(event.target.value),
                            })
                          }
                        />
                      </label>
                    )}
                    <button
                      className={`text-button ${styles.remove}`}
                      type="button"
                      aria-label={`支払い方法 ${index + 1} を削除`}
                      onClick={() => onRemove(payment.key)}
                    >
                      <X size={18} aria-hidden="true" />
                    </button>
                    {index === rows.length - 1 && (
                      <button
                        className={`text-button ${styles.remainderToggle}`}
                        type="button"
                        onClick={() =>
                          onSetAutoTotal(
                            !autoTotal,
                            isAutoRemainder ? String(Math.max(0, remainingAmount)) : undefined,
                          )
                        }
                      >
                        {autoTotal ? "残額を変更" : "残額を自動計算"}
                      </button>
                    )}
                  </>
                )}
                {error && (
                  <small className={styles.error} id={errorId} role="alert">
                    {error === "paymentAccount"
                      ? "支払い方法を選択してください"
                      : "決済額を確認してください"}
                  </small>
                )}
              </div>
            );
          })}
        </div>
      )}
      {(canSplit || (split && difference !== 0)) && (
        <div className={styles.actions}>
          {canSplit && (
            <button
              className="text-button"
              type="button"
              onClick={() => {
                newPaymentKey.current = onAdd();
              }}
            >
              <Plus size={14} aria-hidden="true" />
              分けて支払う
            </button>
          )}
          {difference !== 0 && (
            <output className={styles.error}>
              {difference > 0 ? "不足" : "超過"} {yen(Math.abs(difference))}
            </output>
          )}
        </div>
      )}
    </section>
  );
}
