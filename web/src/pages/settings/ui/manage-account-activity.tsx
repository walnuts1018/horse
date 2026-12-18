import { Check, Plus } from "lucide-react";

import type { Household } from "../../../shared/api";

import { isOneOf } from "../../../shared/lib/guard";
import { InlineError } from "../../../shared/ui";
import { useAccountActivity } from "../model/account-activity";

import styles from "./settings-page.module.css";

const yen = (amount: number) =>
  new Intl.NumberFormat("ja-JP", {
    style: "currency",
    currency: "JPY",
    maximumFractionDigits: 0,
  }).format(amount);

export function ManageAccountActivity({
  household,
  hidden,
  onNotice,
  onFormClean,
  onPendingChange,
  onRecorded,
}: {
  household: Household;
  hidden: boolean;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onFormClean: (formID: string) => void;
  onPendingChange: (pending: boolean) => void;
  onRecorded: () => void | Promise<void>;
}) {
  const activity = useAccountActivity({
    householdId: household.id,
    accounts: household.accounts,
    enabled: !hidden,
    onNotice,
    onFormClean,
    onPendingChange,
    onRecorded,
  });

  return (
    <section className={`panel ${styles.settingsSection}`} hidden={hidden} aria-label="資金の記録">
      <details open={Boolean(activity.pendingIncomeIntent) || undefined}>
        <summary className={styles.disclosureSummary}>入金</summary>
        <form
          className={styles.accountForm}
          data-unsaved-id="account-income"
          onSubmit={(event) => void activity.saveIncome(event)}
        >
          <label>
            入金先
            <select
              aria-label="入金先"
              value={activity.incomeAccountId}
              disabled={activity.pending || Boolean(activity.pendingIncomeIntent)}
              onChange={(event) => activity.setIncomeAccountId(event.target.value)}
              required
            >
              <option value="">選択</option>
              {household.accounts
                .filter((account) => account.kind !== "CARD")
                .map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.name}
                  </option>
                ))}
            </select>
          </label>
          <label>
            入金額(円)
            <input
              type="number"
              min="1"
              disabled={activity.pending || Boolean(activity.pendingIncomeIntent)}
              value={activity.incomeAmount}
              onChange={(event) => activity.setIncomeAmount(event.target.value)}
              required
            />
          </label>
          <label>
            日時
            <input
              type="datetime-local"
              disabled={activity.pending || Boolean(activity.pendingIncomeIntent)}
              value={activity.incomeDate}
              onChange={(event) => activity.setIncomeDate(event.target.value)}
              required
            />
          </label>
          <label className={styles.fullField}>
            摘要(任意)
            <input
              value={activity.incomeDescription}
              disabled={activity.pending || Boolean(activity.pendingIncomeIntent)}
              onChange={(event) => activity.setIncomeDescription(event.target.value)}
            />
          </label>
          <button
            type="submit"
            className={`button ${styles.formSubmit}`}
            disabled={
              activity.pending || (!activity.pendingIncomeIntent && !activity.incomeAccountId)
            }
          >
            <Plus size={15} />
            {activity.pendingIncomeIntent ? "入金を再試行" : "入金を記録"}
          </button>
        </form>
      </details>
      {(activity.canTransfer || activity.canPayCard || activity.pendingMovementIntent) && (
        <details open={Boolean(activity.pendingMovementIntent) || undefined}>
          <summary className={styles.disclosureSummary}>移動・カードの支払い</summary>
          <form
            className={styles.accountForm}
            data-unsaved-id="account-movement"
            onSubmit={(event) => void activity.saveMovement(event)}
          >
            <label>
              種類
              <select
                aria-label="移動の種類"
                value={activity.movementKind}
                disabled={activity.pending || Boolean(activity.pendingMovementIntent)}
                onChange={(event) => {
                  if (isOneOf(event.target.value, ["TRANSFER", "CARD_BILL_PAYMENT"]))
                    activity.setMovementKind(event.target.value);
                }}
              >
                {(activity.canTransfer ||
                  (activity.pendingMovementIntent && activity.movementKind === "TRANSFER")) && (
                  <option value="TRANSFER">口座間の移動</option>
                )}
                {(activity.canPayCard ||
                  (activity.pendingMovementIntent &&
                    activity.movementKind === "CARD_BILL_PAYMENT")) && (
                  <option value="CARD_BILL_PAYMENT">カード請求の支払い</option>
                )}
              </select>
            </label>
            <label>
              移動元
              <select
                aria-label="移動元"
                value={activity.movementFrom}
                disabled={activity.pending || Boolean(activity.pendingMovementIntent)}
                onChange={(event) => activity.setMovementFrom(event.target.value)}
                required
              >
                <option value="">選択</option>
                {household.accounts
                  .filter((account) =>
                    activity.movementKind === "TRANSFER"
                      ? account.kind !== "CARD"
                      : account.kind === "BANK",
                  )
                  .map((account) => (
                    <option key={account.id} value={account.id}>
                      {account.name}
                    </option>
                  ))}
              </select>
            </label>
            <label>
              移動先
              <select
                aria-label="移動先"
                value={activity.movementTo}
                disabled={activity.pending || Boolean(activity.pendingMovementIntent)}
                onChange={(event) => activity.setMovementTo(event.target.value)}
                required
              >
                <option value="">選択</option>
                {household.accounts
                  .filter((account) =>
                    activity.movementKind === "TRANSFER"
                      ? account.kind !== "CARD" && account.id !== activity.movementFrom
                      : account.kind === "CARD",
                  )
                  .map((account) => (
                    <option key={account.id} value={account.id}>
                      {account.name}
                    </option>
                  ))}
              </select>
            </label>
            <label>
              移動額(円)
              <input
                type="number"
                min="1"
                disabled={activity.pending || Boolean(activity.pendingMovementIntent)}
                value={activity.movementAmount}
                onChange={(event) => activity.setMovementAmount(event.target.value)}
                required
              />
            </label>
            <label>
              日時
              <input
                type="datetime-local"
                disabled={activity.pending || Boolean(activity.pendingMovementIntent)}
                value={activity.movementDate}
                onChange={(event) => activity.setMovementDate(event.target.value)}
                required
              />
            </label>
            <label className={styles.fullField}>
              摘要(任意)
              <input
                value={activity.movementDescription}
                disabled={activity.pending || Boolean(activity.pendingMovementIntent)}
                onChange={(event) => activity.setMovementDescription(event.target.value)}
              />
            </label>
            <button
              type="submit"
              className={`button ${styles.formSubmit}`}
              disabled={
                activity.pending ||
                (!activity.pendingMovementIntent &&
                  (!activity.movementFrom ||
                    !activity.movementTo ||
                    activity.movementFrom === activity.movementTo))
              }
            >
              <Check size={15} />
              {activity.pendingMovementIntent ? "移動を再試行" : "移動を記録"}
            </button>
          </form>
        </details>
      )}
      <div className={styles.settingsRows}>
        {activity.incomes.map((income) => (
          <div className={styles.settingRow} key={income.id}>
            <div>
              <b>外部入金</b>
              <small>
                {new Date(income.occurredAt).toLocaleDateString("ja-JP")} ·{" "}
                {household.accounts.find((account) => account.id === income.accountId)?.name} ·{" "}
                {income.description}
              </small>
            </div>
            <strong>{yen(income.amountYen)}</strong>
          </div>
        ))}
        {activity.incomePageError && <InlineError message={activity.incomePageError} />}
        {activity.incomeHasNextPage && (
          <button
            type="button"
            className="button button-soft"
            disabled={activity.incomePageLoading}
            onClick={() => void activity.loadMoreIncomes()}
          >
            {activity.incomePageLoading ? "読み込み中" : "入金履歴をさらに表示"}
          </button>
        )}
        {activity.movements.map((movement) => (
          <div className={styles.settingRow} key={movement.id}>
            <div>
              <b>{movement.kind === "CARD_BILL_PAYMENT" ? "カード請求の支払い" : "口座移動"}</b>
              <small>
                {new Date(movement.occurredAt).toLocaleDateString("ja-JP")} ·{" "}
                {movement.fromAccount.name} → {movement.toAccount.name} · {movement.description}
              </small>
            </div>
            <strong>{yen(movement.amountYen)}</strong>
          </div>
        ))}
        {activity.movementPageError && <InlineError message={activity.movementPageError} />}
        {activity.movementHasNextPage && (
          <button
            type="button"
            className="button button-soft"
            disabled={activity.movementPageLoading}
            onClick={() => void activity.loadMoreMovements()}
          >
            {activity.movementPageLoading ? "読み込み中" : "口座移動履歴をさらに表示"}
          </button>
        )}
      </div>
    </section>
  );
}
