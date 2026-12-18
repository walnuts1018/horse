import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { SettlementEvidence, SettlementWithEvidence } from "../api/read-settlement";
import type { FundingIntent } from "../model/pending-ledger-mutations";

import { isSharedPool, type Household } from "../../../shared/api";
import { japanMonth } from "../../../shared/lib";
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
  canRecordFunding,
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
  canRecordFunding: boolean;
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
  const destinationAccounts = household.accounts.filter((account) => {
    const pool = poolsById.get(account.poolId ?? "");
    return account.kind !== "CARD" && pool !== undefined && isSharedPool(pool);
  });
  const reference = settlement?.__typename === "OpenSettlement" ? settlement.pendingPreview : null;
  const referenceDue = reference ? settlementFundingDue(reference.lines) : totalDue;
  const differences = reference?.differences.filter(
    ({ amountDueDifferenceYen }) => amountDueDifferenceYen !== 0,
  );
  const showReference = referenceDue !== totalDue || Boolean(differences?.length);
  const closed = settlement?.__typename === "ClosedSettlement";
  const depositControls =
    canRecordFunding && settlement?.lines.some((line) => line.amountDueYen > 0);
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
          <h2 id="settlement-due">{closed ? "確定入金額" : "入金残高"}</h2>
          {closed && <span className="settlement-state">締め済み</span>}
        </div>
        <p className="settlement-number settlement-number-total">
          {settlement ? formatSettlementYen(totalDue) : "—"}
        </p>
        {showReference && (
          <details className="settlement-reference">
            <summary className="settlement-disclosure-row">
              <span>未確認込み</span>
              <b className="settlement-number">{formatSettlementYen(referenceDue)}</b>
              <ChevronDown size={16} aria-hidden="true" />
            </summary>
            {Boolean(differences?.length) && (
              <dl className="settlement-breakdown">
                {differences?.map(({ memberId, amountDueDifferenceYen }) => (
                  <div key={memberId}>
                    <dt>{memberNames.get(memberId) ?? "メンバー"}</dt>
                    <dd>{formatSettlementYen(amountDueDifferenceYen)}</dd>
                  </div>
                ))}
              </dl>
            )}
          </details>
        )}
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
      {depositControls && destinationAccounts.length > 0 && (
        <label className="settlement-account-select settlement-destination">
          <span>入金先</span>
          <select
            value={fundingDestinationAccountId}
            disabled={pending || retries.length > 0}
            onChange={(event) => onFundingDestinationChange(event.currentTarget.value)}
          >
            <option value="">共用プール</option>
            {destinationAccounts.map((account) => (
              <option key={account.id} value={account.id}>
                {account.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {settlement && settlement.lines.length > 0 && (
        <ul className="settlement-members" aria-label="メンバー別入金残高">
          {settlement.lines.map((line) => {
            const due = line.amountDueYen;
            const amount = fundingAmounts[line.memberId] ?? String(due);
            const validAmount = parseSettlementYen(amount) !== null;
            const sourceAccount = fundingSourceAccounts[line.memberId] ?? "";
            const sourceAccounts = household.accounts.filter((account) => {
              const pool = poolsById.get(account.poolId ?? "");
              return pool?.__typename === "PersonalPool" && pool.ownerMemberId === line.memberId;
            });
            const editable = canRecordFunding && due > 0 && !pendingFunding[line.memberId];
            const dirty =
              amount !== String(due) ||
              sourceAccount !== (savedFundingSourceAccounts[line.memberId] ?? "") ||
              fundingDestinationAccountId !== savedFundingDestinationAccountId;
            const components = [
              ["今月予定", line.scheduledYen],
              ["前月残高", line.priorBalanceYen],
              ["月次調整", line.monthlyAdjustmentYen],
              ["入金済み", line.paidYen],
              ["立替充当", line.advanceCreditYen],
            ] as const;

            return (
              <li key={line.memberId}>
                <details className="settlement-member">
                  <summary className="settlement-disclosure-row">
                    <b>{line.memberName}</b>
                    <span className="settlement-member-amount">
                      {due < 0 && <small>控除</small>}
                      {editable && <small className="settlement-member-action">入金</small>}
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
                            入金を記録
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
    </section>
  );
}
