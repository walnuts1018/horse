import { ArrowRightLeft } from "lucide-react";
import { useId, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { normalizeSettlementYen } from "../model/settlement-view";

import "./settlement-transfer-form.css";

const transferActions = [
  { kind: "ADVANCE", label: "精算送金" },
  { kind: "LOAN", label: "貸付" },
  { kind: "GIFT", label: "贈与" },
] as const;

export function SettlementTransferForm({
  household,
  pending,
  hasPendingTransfer,
  transferKind,
  transferFrom,
  transferTo,
  transferPaymentAccountId,
  transferDestinationAccountId,
  transferAmount,
  transferDate,
  maxTransferDate,
  transferDescription,
  invalidTransferAmount,
  invalidTransferDate,
  onSubmit,
  onKindChange,
  onFromChange,
  onToChange,
  onSwap,
  onDateChange,
  onPaymentAccountChange,
  onDestinationAccountChange,
  onAmountChange,
  onDescriptionChange,
}: {
  household: Household;
  pending: boolean;
  hasPendingTransfer: boolean;
  transferKind: "ADVANCE" | "LOAN" | "GIFT";
  transferFrom: string;
  transferTo: string;
  transferPaymentAccountId: string;
  transferDestinationAccountId: string;
  transferAmount: string;
  transferDate: string;
  maxTransferDate: string;
  transferDescription: string;
  invalidTransferAmount: boolean;
  invalidTransferDate: boolean;
  onSubmit: (event: SubmitEvent<HTMLFormElement>) => void;
  onKindChange: (kind: "ADVANCE" | "LOAN" | "GIFT") => void;
  onFromChange: (memberId: string) => void;
  onToChange: (memberId: string) => void;
  onSwap: () => void;
  onDateChange: (date: string) => void;
  onPaymentAccountChange: (accountId: string) => void;
  onDestinationAccountChange: (accountId: string) => void;
  onAmountChange: (amount: string) => void;
  onDescriptionChange: (description: string) => void;
}) {
  const fromId = useId();
  const toId = useId();
  const submitHintId = useId();
  const [accountsOpen, setAccountsOpen] = useState(() =>
    Boolean(transferPaymentAccountId || transferDestinationAccountId),
  );
  const destinations = household.accounts.filter((account) => account.kind !== "CARD");
  const readOnly = pending || hasPendingTransfer;
  const submitReason =
    household.members.length < 2
      ? "送金にはメンバーが2人以上必要です。"
      : !transferFrom || !transferTo || transferFrom === transferTo
        ? "送金元と送金先に別のメンバーを選んでください。"
        : !hasPendingTransfer && invalidTransferDate
          ? "送金日に今日以前の日付を入力してください。"
          : invalidTransferAmount
            ? transferAmount
              ? "金額を1円以上の整数で入力してください。"
              : "金額を入力してください。"
            : "";
  return (
    <form className="transfer-form settlement-transfer-entry-form" onSubmit={onSubmit}>
      <fieldset className="transfer-kind">
        <legend>種類</legend>
        <div className="transfer-kind-options">
          {transferActions.map(({ kind, label }) => (
            <label className="transfer-kind-option" key={kind}>
              <input
                type="radio"
                name="transfer-kind"
                value={kind}
                checked={transferKind === kind}
                disabled={readOnly}
                onChange={() => onKindChange(kind)}
              />
              <span>{label}</span>
            </label>
          ))}
        </div>
      </fieldset>
      <div className="transfer-direction">
        <div className="transfer-direction-member">
          <label htmlFor={fromId}>送金元</label>
          <select
            id={fromId}
            value={transferFrom}
            disabled={readOnly}
            onChange={(event) => onFromChange(event.currentTarget.value)}
          >
            {household.members.map((member) => (
              <option value={member.id} key={member.id} disabled={member.id === transferTo}>
                {member.displayName}
              </option>
            ))}
          </select>
        </div>
        <button
          type="button"
          className="icon-button"
          aria-label="送金元と送金先を入れ替える"
          title="送金元と送金先を入れ替える"
          disabled={readOnly || !transferFrom || !transferTo}
          onClick={onSwap}
        >
          <ArrowRightLeft size={18} aria-hidden="true" />
        </button>
        <div className="transfer-direction-member">
          <label htmlFor={toId}>送金先</label>
          <select
            id={toId}
            value={transferTo}
            disabled={readOnly}
            onChange={(event) => onToChange(event.currentTarget.value)}
          >
            {household.members.map((member) => (
              <option value={member.id} key={member.id} disabled={member.id === transferFrom}>
                {member.displayName}
              </option>
            ))}
          </select>
        </div>
      </div>
      <label>
        送金日
        <input
          type="date"
          max={maxTransferDate}
          value={transferDate}
          disabled={readOnly}
          aria-invalid={invalidTransferDate}
          onChange={(event) => onDateChange(event.currentTarget.value)}
          required
        />
      </label>
      <label>
        金額 <small>円</small>
        <input
          inputMode="numeric"
          value={transferAmount}
          disabled={readOnly}
          aria-invalid={transferAmount !== "" && invalidTransferAmount}
          onChange={(event) => onAmountChange(normalizeSettlementYen(event.currentTarget.value))}
          required
        />
      </label>
      <label className="transfer-description">
        メモ <small>任意</small>
        <input
          value={transferDescription}
          disabled={readOnly}
          onChange={(event) => onDescriptionChange(event.target.value)}
        />
      </label>
      {household.accounts.length > 0 && (
        <details
          className="transfer-account-options"
          open={accountsOpen}
          onToggle={(event) => setAccountsOpen(event.currentTarget.open)}
        >
          <summary>
            口座を指定{" "}
            <small>
              {[transferPaymentAccountId, transferDestinationAccountId].filter(Boolean).length
                ? "指定済み"
                : "任意"}
            </small>
          </summary>
          <div className="transfer-form transfer-account-fields">
            <label>
              支払口座
              <select
                value={transferPaymentAccountId}
                disabled={readOnly}
                onChange={(event) => onPaymentAccountChange(event.currentTarget.value)}
              >
                <option value="">口座外</option>
                {household.accounts.map((account) => (
                  <option value={account.id} key={account.id}>
                    {account.name}
                  </option>
                ))}
              </select>
            </label>
            {destinations.length > 0 && (
              <label>
                入金口座
                <select
                  value={transferDestinationAccountId}
                  disabled={readOnly}
                  onChange={(event) => onDestinationAccountChange(event.currentTarget.value)}
                >
                  <option value="">口座外</option>
                  {destinations.map((account) => (
                    <option value={account.id} key={account.id}>
                      {account.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </div>
        </details>
      )}
      <button
        className="button button-primary transfer-submit"
        type="submit"
        disabled={pending || Boolean(submitReason)}
        aria-describedby={submitReason && !pending ? submitHintId : undefined}
      >
        {pending
          ? "記録中…"
          : hasPendingTransfer
            ? "送金を再試行"
            : transferKind === "LOAN"
              ? "貸付を記録"
              : transferKind === "GIFT"
                ? "贈与を記録"
                : "送金を記録"}
      </button>
      <small id={submitHintId} className="settlement-action-hint">
        {pending ? "" : submitReason}
      </small>
    </form>
  );
}
