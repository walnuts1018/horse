import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { SettlementWithEvidence } from "../api/read-settlement";

import { settlementDirections } from "../model/settlement-directions";
import { formatSettlementYen, settlementPeriodLabel } from "../model/settlement-view";

type Direction = NonNullable<ReturnType<typeof settlementDirections>>["personal"][number];

function participantKey(participant: Direction["from"]) {
  return participant.kind === "shared" ? "shared" : `member:${participant.id}`;
}

function DirectionRows({ label, rows }: { label: string; rows: Direction[] }) {
  if (!rows.length) return null;
  return (
    <ul className="settlement-members" aria-label={label}>
      {rows.map(({ from, to, amountYen }) => (
        <li
          key={JSON.stringify([participantKey(from), participantKey(to)])}
          className="settlement-outstanding-row"
        >
          <b>
            {from.name}から{to.name}へ
          </b>
          <b className="settlement-number">{formatSettlementYen(amountYen)}</b>
        </li>
      ))}
    </ul>
  );
}

function DirectionalAmount({ amountYen }: { amountYen: number }) {
  return (
    <span className="settlement-member-amount">
      {amountYen !== 0 && <small>{amountYen > 0 ? "受取分" : "支払分"}</small>}
      <b className="settlement-number">{formatSettlementYen(Math.abs(amountYen))}</b>
    </span>
  );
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
  const directions =
    outstanding && settlementDirections(outstanding.members, outstanding.sharedCarryYen);
  const hasUnconfirmed = (outstanding?.unknownPayerYen ?? 0) > 0;
  return (
    <>
      <section className="panel settlement-statement" aria-labelledby="settlement-now">
        <div className="settlement-summary-heading">
          <h2 id="settlement-now">現在の未精算額</h2>
          {directions?.isProposal && <span className="settlement-state">送金案</span>}
        </div>
        {outstanding && (
          <>
            {directions ? (
              directions.personal.length || directions.shared.length ? (
                <>
                  {hasUnconfirmed && <p className="settlement-known-label">確認済みの取引</p>}
                  <DirectionRows
                    label={directions.isProposal ? "メンバー間の送金案" : "メンバー間の未精算額"}
                    rows={directions.personal}
                  />
                  <DirectionRows
                    label={directions.isProposal ? "共用口座との送金案" : "共用口座との未精算額"}
                    rows={directions.shared}
                  />
                </>
              ) : (
                <p className="settlement-known-label">
                  {hasUnconfirmed ? "確認済みの取引に未精算額なし" : "未精算なし"}
                </p>
              )
            ) : (
              <ul className="settlement-members" aria-label="メンバー別の未精算額">
                {outstanding.members.map(({ memberId, memberName, netYen }) => (
                  <li key={memberId} className="settlement-outstanding-row">
                    <b>{memberName || "元メンバー"}</b>
                    <DirectionalAmount amountYen={netYen} />
                  </li>
                ))}
              </ul>
            )}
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
                  [
                    member.personalPaymentsYen < 0 ? "個人立替の返金" : "個人立替",
                    member.personalPaymentsYen,
                  ],
                  ["共用への入金", member.sharedDepositsYen],
                  [member.costShareYen < 0 ? "負担の減額" : "負担額", -member.costShareYen],
                  [
                    member.settledYen < 0
                      ? "精算で受取済み"
                      : member.settledYen > 0
                        ? "精算で支払済み"
                        : "精算済み",
                    member.settledYen,
                  ],
                ] as const;
                return (
                  <li key={member.memberId}>
                    <details className="settlement-member">
                      <summary className="settlement-disclosure-row">
                        <b>{member.memberName || "元メンバー"}</b>
                        <DirectionalAmount
                          amountYen={components.reduce((net, [, amount]) => net + amount, 0)}
                        />
                        <ChevronDown size={16} aria-hidden="true" />
                      </summary>
                      <div className="settlement-member-detail">
                        <dl className="settlement-breakdown">
                          {components.map(([label, amount]) => (
                            <div key={label}>
                              <dt>{label}</dt>
                              <dd>{formatSettlementYen(Math.abs(amount))}</dd>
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
