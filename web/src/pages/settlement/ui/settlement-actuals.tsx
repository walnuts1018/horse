import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { SettlementWithEvidence } from "../api/read-settlement";

import { formatSettlementYen } from "../model/settlement-view";

function signedYen(amountYen: number) {
  return `${amountYen > 0 ? "+" : ""}${formatSettlementYen(amountYen)}`;
}

export function SettlementActuals({
  settlement,
  householdId,
}: {
  settlement: SettlementWithEvidence | null;
  householdId?: string;
}) {
  const actuals = settlement?.actuals;
  return (
    <section className="panel settlement-statement" aria-labelledby="settlement-actuals">
      <div className="settlement-summary-heading">
        <h2 id="settlement-actuals">差し引き</h2>
        {settlement && (
          <span className="settlement-state">
            {settlement.__typename === "ClosedSettlement" ? "締め済み" : "確認済みのみ"}
          </span>
        )}
      </div>
      {actuals && (
        <>
          <ul className="settlement-members" aria-label="メンバー別の精算額">
            {actuals.members.map((member) => {
              const components = [
                ["個人立替", member.personalPaymentsYen],
                ["共用への入金", member.sharedDepositsYen],
                ["負担額", -member.costShareYen],
                ["精算済み", member.settledYen],
                ["繰越", member.priorNetYen],
              ] as const;
              return (
                <li key={member.memberId}>
                  <details className="settlement-member">
                    <summary className="settlement-disclosure-row">
                      <b>{member.memberName || "元メンバー"}</b>
                      <b className="settlement-number">{signedYen(member.netYen)}</b>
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
            <div>
              <dt>{actuals.sharedCarryYen < 0 ? "共用の不足" : "共用の繰越"}</dt>
              <dd>{formatSettlementYen(Math.abs(actuals.sharedCarryYen))}</dd>
            </div>
            {actuals.unknownPayerYen > 0 && (
              <div>
                <dt>支払い元が未確認</dt>
                <dd>{formatSettlementYen(actuals.unknownPayerYen)}</dd>
              </div>
            )}
          </dl>
          {householdId && settlement?.__typename === "OpenSettlement" && (
            <Link
              className="text-button settlement-review-link"
              to="/households/$householdId/ledger"
              params={{ householdId }}
              search={{ reviewStatusFilter: "PENDING", toMonth: settlement.period }}
            >
              確認待ちの購入
            </Link>
          )}
        </>
      )}
    </section>
  );
}
