import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { Household } from "../../../shared/api";
import type { SettlementEvidence, SettlementWithEvidence } from "../api/read-settlement";
import type { FundingIntent } from "../model/pending-ledger-mutations";

import { japanMonth } from "../../../shared/lib";
import { fundingDestinations } from "../model/settlement-funding";
import {
  formatSettlementYen,
  normalizeSettlementYen,
  parseSettlementYen,
  settlementFundingDue,
  settlementPeriodLabel,
} from "../model/settlement-view";

export function SettlementPreview({
  household,
  settlement,
  totalDue,
  pending,
  isCurrentOpen,
  pendingFunding,
  fundingSourceAccounts,
  fundingAmounts,
  fundingDestinationAccountId,
  savedFundingSourceAccounts,
  savedFundingDestinationAccountId,
  onFundingSourceChange,
  onFundingAmountChange,
  onFundingDestinationChange,
  onRecordFunding,
  onRestoreFunding,
}: {
  household: Household;
  settlement: SettlementWithEvidence | null;
  totalDue: number;
  pending: boolean;
  isCurrentOpen: boolean;
  pendingFunding: Partial<Record<string, FundingIntent>>;
  fundingSourceAccounts: Record<string, string>;
  fundingAmounts: Partial<Record<string, string>>;
  fundingDestinationAccountId: string;
  savedFundingSourceAccounts: Record<string, string>;
  savedFundingDestinationAccountId: string;
  onFundingSourceChange: (memberId: string, accountId: string) => void;
  onFundingAmountChange: (memberId: string, amount: string) => void;
  onFundingDestinationChange: (accountId: string) => void;
  onRecordFunding: (memberId: string) => void;
  onRestoreFunding: (memberId: string) => void;
}) {
  const poolsById = new Map(household.pools.map((pool) => [pool.id, pool]));
  const { accounts: destinationAccounts, defaultPool } = fundingDestinations(household);
  const selectedAccount = destinationAccounts.find(({ id }) => id === fundingDestinationAccountId);
  const destinationReady = Boolean(
    selectedAccount || (!fundingDestinationAccountId && defaultPool),
  );
  const reference = settlement?.__typename === "OpenSettlement" ? settlement.pendingPreview : null;
  const referenceDue = reference ? settlementFundingDue(reference.lines) : totalDue;
  const differences = reference?.differences.filter(
    ({ amountDueDifferenceYen }) => amountDueDifferenceYen !== 0,
  );
  const showReference = referenceDue !== totalDue || Boolean(differences?.length);
  const closed = settlement?.__typename === "ClosedSettlement";
  const summaryLabel = closed ? "確定した支払額" : "支払う額";
  const depositControls = isCurrentOpen && settlement?.lines.some((line) => line.amountDueYen > 0);
  const retries = household.members.flatMap((member) => {
    const intent = pendingFunding[member.id];
    return intent ? [{ member, intent }] : [];
  });
  const memberNames = new Map(
    [...(reference?.lines ?? []), ...(settlement?.lines ?? [])].map(({ memberId, memberName }) => [
      memberId,
      memberName,
    ]),
  );

  return (
    <section className="panel settlement-statement" aria-labelledby="settlement-due">
      <div className="settlement-summary">
        <div className="settlement-summary-heading">
          <h2 id="settlement-due">{summaryLabel}</h2>
          {settlement && (
            <span className="settlement-state">{closed ? "締め済み" : "確認済みのみ"}</span>
          )}
        </div>
        <p className="settlement-number settlement-number-total">
          {settlement ? formatSettlementYen(totalDue) : "—"}
        </p>
      </div>
      {retries.length > 0 && (
        <ul className="settlement-retries" aria-label="未送信の入金">
          {retries.map(({ member, intent }) => (
            <li key={member.id}>
              <div>
                <b>{member.displayName}</b>
                <span>{settlementPeriodLabel(japanMonth(new Date(intent.input.occurredAt)))}</span>
              </div>
              <b className="settlement-number">{formatSettlementYen(intent.input.amountYen)}</b>
              <button
                className="button button-soft"
                type="button"
                disabled={pending}
                onClick={() => onRecordFunding(member.id)}
              >
                入金を再試行
              </button>
            </li>
          ))}
        </ul>
      )}
      {depositControls && (
        <div className="settlement-destination">
          {destinationAccounts.length > 0 ? (
            <label className="settlement-account-select settlement-destination-control">
              <span>入金先</span>
              <select
                value={selectedAccount?.id ?? ""}
                disabled={pending || retries.length > 0}
                onChange={(event) => onFundingDestinationChange(event.currentTarget.value)}
              >
                <option value="" disabled={!defaultPool}>
                  {defaultPool ? `${defaultPool.name}（口座指定なし）` : "選択してください"}
                </option>
                {destinationAccounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.name}
                  </option>
                ))}
              </select>
            </label>
          ) : defaultPool ? (
            <div className="settlement-destination-note">
              <span>入金先</span>
              <b>{defaultPool.name}</b>
            </div>
          ) : (
            <Link
              className="text-button"
              to="/households/$householdId/settings"
              params={{ householdId: household.id }}
              search={{ tab: "accounts" }}
              hash="payment-source-settings"
            >
              入金先を設定
            </Link>
          )}
        </div>
      )}
      {settlement && settlement.lines.length > 0 && (
        <ul className="settlement-members" aria-label="メンバー別の精算額">
          {settlement.lines.map((line) => {
            const due = line.amountDueYen;
            const amount = fundingAmounts[line.memberId] ?? String(due);
            const validAmount = parseSettlementYen(amount) !== null;
            const sourceAccount = fundingSourceAccounts[line.memberId] ?? "";
            const sourceAccounts = household.accounts.filter((account) => {
              const pool = poolsById.get(account.poolId ?? "");
              return pool?.__typename === "PersonalPool" && pool.ownerMemberId === line.memberId;
            });
            const editable =
              isCurrentOpen && destinationReady && due > 0 && !pendingFunding[line.memberId];
            const dirty =
              amount !== String(due) ||
              sourceAccount !== (savedFundingSourceAccounts[line.memberId] ?? "") ||
              fundingDestinationAccountId !== savedFundingDestinationAccountId;
            const components = [
              ["入金予定", line.scheduledYen],
              ["前月残高", line.priorBalanceYen],
              ["今月の調整", line.monthlyAdjustmentYen],
              ["入金済み", line.paidYen],
              ["立替控除", line.advanceCreditYen],
            ] as const;

            return (
              <li key={line.memberId}>
                <details className="settlement-member">
                  <summary className="settlement-disclosure-row">
                    <b>{line.memberName}</b>
                    <span className="settlement-member-amount">
                      {due !== 0 && (
                        <small className={due > 0 ? "settlement-member-action" : undefined}>
                          {due > 0 ? "支払い" : "繰越"}
                        </small>
                      )}
                      <b className="settlement-number">{formatSettlementYen(Math.abs(due))}</b>
                    </span>
                    <ChevronDown size={16} aria-hidden="true" />
                  </summary>
                  <div className="settlement-member-detail">
                    {editable && (
                      <form
                        className="settlement-funding-form"
                        onSubmit={(event) => {
                          event.preventDefault();
                          if (!pending && validAmount) onRecordFunding(line.memberId);
                        }}
                      >
                        {sourceAccounts.length > 0 && (
                          <label className="settlement-account-select">
                            <span>支払元</span>
                            <select
                              value={sourceAccount}
                              disabled={pending}
                              onChange={(event) =>
                                onFundingSourceChange(line.memberId, event.currentTarget.value)
                              }
                            >
                              <option value="">口座外</option>
                              {sourceAccounts.map((account) => (
                                <option key={account.id} value={account.id}>
                                  {account.name}
                                </option>
                              ))}
                            </select>
                          </label>
                        )}
                        <label className="settlement-account-select">
                          <span>入金額</span>
                          <input
                            type="text"
                            inputMode="numeric"
                            required
                            value={amount}
                            aria-invalid={amount !== "" && !validAmount}
                            disabled={pending}
                            onChange={(event) =>
                              onFundingAmountChange(
                                line.memberId,
                                normalizeSettlementYen(event.currentTarget.value),
                              )
                            }
                          />
                        </label>
                        <div className="settlement-funding-actions">
                          {dirty && (
                            <button
                              className="button button-soft"
                              type="button"
                              disabled={pending}
                              onClick={() => onRestoreFunding(line.memberId)}
                            >
                              入力を戻す
                            </button>
                          )}
                          <button
                            className="button button-primary"
                            type="submit"
                            disabled={pending || !validAmount}
                          >
                            {pending ? "記録中…" : "入金を記録"}
                          </button>
                        </div>
                      </form>
                    )}
                    <dl className="settlement-breakdown">
                      {components.map(([label, amountYen]) => (
                        <div key={label}>
                          <dt>{label}</dt>
                          <dd>{formatSettlementYen(amountYen)}</dd>
                        </div>
                      ))}
                    </dl>
                    {line.evidence.length > 0 && (
                      <ul className="settlement-evidence-list" aria-label="関連明細">
                        {line.evidence.map((evidence: SettlementEvidence) => (
                          <li key={`${evidence.kind}:${evidence.sourceId}`}>
                            {evidence.purchaseId ? (
                              <Link
                                to="/households/$householdId/ledger"
                                params={{ householdId: household.id }}
                                search={{ purchaseId: evidence.purchaseId, viewMode: "purchases" }}
                              >
                                {evidence.label || "購入"}
                              </Link>
                            ) : (
                              <span>{evidence.label || evidence.kind}</span>
                            )}
                            <b className="settlement-number">
                              {formatSettlementYen(evidence.amountYen)}
                            </b>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                </details>
              </li>
            );
          })}
        </ul>
      )}
      {showReference && settlement?.__typename === "OpenSettlement" && (
        <details className="settlement-reference">
          <summary className="settlement-disclosure-row">
            <span>未確認を含む</span>
            <b className="settlement-number">{formatSettlementYen(referenceDue)}</b>
            <ChevronDown size={16} aria-hidden="true" />
          </summary>
          {differences && differences.length > 0 && (
            <dl className="settlement-breakdown">
              {differences.map(({ memberId, amountDueDifferenceYen }) => (
                <div key={memberId}>
                  <dt>{memberNames.get(memberId) ?? "メンバー"}</dt>
                  <dd>
                    {amountDueDifferenceYen > 0 ? "+" : ""}
                    {formatSettlementYen(amountDueDifferenceYen)}
                  </dd>
                </div>
              ))}
            </dl>
          )}
          <Link
            className="text-button settlement-review-link"
            to="/households/$householdId/ledger"
            params={{ householdId: household.id }}
            search={{ reviewStatusFilter: "PENDING", toMonth: settlement.period }}
          >
            未確認の取引
          </Link>
        </details>
      )}
    </section>
  );
}
