import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { SettlementWithEvidence } from "../api/read-settlement";

import { formatSettlementYen, settlementPeriodLabel } from "../model/settlement-view";

function signedYen(amountYen: number) {
  return `${amountYen > 0 ? "+" : ""}${formatSettlementYen(amountYen)}`;
}

export function SettlementActuals({
  settlement,
  currentSettlement,
  householdId,
}: {
  settlement: SettlementWithEvidence | null;
  currentSettlement: SettlementWithEvidence | null;
  householdId?: string;
}) {
  const actuals = settlement?.actuals;
  const outstanding = currentSettlement?.actuals;
  return (
    <>
      <section className="panel settlement-statement" aria-labelledby="settlement-now">
        <div className="settlement-summary-heading">
          <h2 id="settlement-now">現在の未精算額</h2>
        </div>
        {outstanding && (
          <>
            <ul className="settlement-members" aria-label="メンバー別の未精算額">
              {outstanding.members.map((member) => (
                <li key={member.memberId} className="settlement-outstanding-row">
                  <b>{member.memberName || "元メンバー"}</b>
                  <b className="settlement-number">{signedYen(member.netYen)}</b>
                </li>
              ))}
            </ul>
            <dl className="settlement-breakdown">
              <div>
                <dt>{outstanding.sharedCarryYen < 0 ? "共用の不足" : "共用の残り"}</dt>
                <dd>{formatSettlementYen(Math.abs(outstanding.sharedCarryYen))}</dd>
              </div>
              {outstanding.unknownPayerYen > 0 && (
                <div>
                  <dt>支払い元が未確認</dt>
                  <dd>{formatSettlementYen(outstanding.unknownPayerYen)}</dd>
                </div>
              )}
            </dl>
          </>
        )}
      </section>
      <section className="panel settlement-statement" aria-labelledby="settlement-actuals">
        <div className="settlement-summary-heading">
          <h2 id="settlement-actuals">月別の内訳</h2>
          {settlement && (
            <span className="settlement-state">{settlementPeriodLabel(settlement.period)}</span>
          )}
        </div>
        {actuals && (
          <>
            <ul className="settlement-members" aria-label="メンバー別の月間収支">
              {actuals.members.map((member) => {
                const components = [
                  ["個人立替", member.personalPaymentsYen],
                  ["共用への入金", member.sharedDepositsYen],
                  ["負担額", -member.costShareYen],
                  ["精算済み", member.settledYen],
                ] as const;
                return (
                  <li key={member.memberId}>
                    <details className="settlement-member">
                      <summary className="settlement-disclosure-row">
                        <b>{member.memberName || "元メンバー"}</b>
                        <b className="settlement-number">
                          {signedYen(components.reduce((net, [, amount]) => net + amount, 0))}
                        </b>
                        <ChevronDown size={16} aria-hidden="true" />
                      </summary>
                      <div className="settlement-member-detail">
                        <dl className="settlement-breakdown">
                          {components.map(([label, amount]) => (
                            <div key={label}>
                              <dt>{label}</dt>
                              <dd>{signedYen(amount)}</dd>
                            </div>
                          ))}
                        </dl>
                      </div>
                    </details>
                  </li>
                );
              })}
            </ul>
            <dl className="settlement-breakdown">
              <div>
                <dt>共用への入金</dt>
                <dd>{formatSettlementYen(actuals.sharedDepositsYen)}</dd>
              </div>
              <div>
                <dt>共用からの支払い</dt>
                <dd>{formatSettlementYen(actuals.sharedExpensesYen)}</dd>
              </div>
            </dl>
            {householdId && settlement && (
              <Link
                className="text-button settlement-review-link"
                to="/households/$householdId/ledger"
                params={{ householdId }}
                search={{
                  reviewStatusFilter: "PENDING",
                  fromMonth: settlement.period,
                  toMonth: settlement.period,
                }}
              >
                確認待ちの購入
              </Link>
            )}
          </>
        )}
      </section>
    </>
  );
}
