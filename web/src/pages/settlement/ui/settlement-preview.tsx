import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { Household } from "../../../shared/api";
import type { SettlementEvidence, SettlementWithEvidence } from "../api/read-settlement";

import { formatSettlementYen, settlementFundingDue } from "../model/settlement-view";

export function SettlementPreview({
  household,
  settlement,
  totalDue,
}: {
  household: Household;
  settlement: SettlementWithEvidence | null;
  totalDue: number;
}) {
  const reference = settlement?.__typename === "OpenSettlement" ? settlement.pendingPreview : null;
  const referenceDue = reference ? settlementFundingDue(reference.lines) : totalDue;
  const differences = reference?.differences.filter(
    ({ amountDueDifferenceYen }) => amountDueDifferenceYen !== 0,
  );
  const showReference = referenceDue !== totalDue || Boolean(differences?.length);
  const closed = settlement?.__typename === "ClosedSettlement";
  const summaryLabel = closed ? "確定した支払額" : "支払う額";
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
            <span className="settlement-state">{closed ? "確定済み" : "確認済みのみ"}</span>
          )}
        </div>
        <p className="settlement-number settlement-number-total">
          {settlement ? formatSettlementYen(totalDue) : "—"}
        </p>
      </div>
      {settlement && settlement.lines.length > 0 && (
        <ul className="settlement-members" aria-label="メンバー別の精算額">
          {settlement.lines.map((line) => {
            const due = line.amountDueYen;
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
