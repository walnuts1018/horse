import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";

import type { SettlementWithEvidence } from "../api/read-settlement";
import type {
  settlementDepositPlan,
  sharedDepositDestination,
} from "../model/settlement-deposit-plan";

import { settlementDirections } from "../model/settlement-directions";
import { formatSettlementYen } from "../model/settlement-view";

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
  loadError,
  householdId,
  sharedDestination,
  depositPlan,
  canOpenDeposit,
  pending,
  onOpenDeposit,
}: {
  settlement: SettlementWithEvidence | null;
  loadError: string;
  householdId: string;
  sharedDestination: ReturnType<typeof sharedDepositDestination> | null;
  depositPlan: ReturnType<typeof settlementDepositPlan>;
  canOpenDeposit: (memberId: string, amountYen: number) => boolean;
  pending: boolean;
  onOpenDeposit: (memberId: string, amountYen: number, trigger: HTMLButtonElement) => void;
}) {
  const outstanding = settlement?.actuals;
  const directions =
    outstanding && settlementDirections(outstanding.members, outstanding.sharedCarryYen);
  const hasUnknownPayer = (outstanding?.unknownPayerYen ?? 0) > 0;
  const hasPendingEstimate = depositPlan.some(({ pendingYen }) => pendingYen !== null);
  const hasDepositsDue = depositPlan.some(({ amountYen }) => amountYen > 0);
  const shared = sharedDestination === "shared";
  const credits = outstanding?.members.filter(({ netYen }) => netYen > 0) ?? [];
  const directPaymentPlan =
    shared && directions?.personal.length
      ? [...directions.personal, ...directions.shared.filter(({ from }) => from.kind === "member")]
      : [];
  return (
    <section className="panel settlement-statement" aria-labelledby="settlement-now">
      <div className="settlement-summary-heading">
        <h2 id="settlement-now">現在の未精算額</h2>
        {!shared && directions?.isProposal && <span className="settlement-state">送金案</span>}
      </div>
      {!settlement && !loadError && (
        <output className="settlement-known-label settlement-loading">精算を集計しています…</output>
      )}
      {outstanding && (
        <>
          {shared ? (
            <>
              {!hasDepositsDue && (
                <p className="settlement-known-label">
                  {credits.length || depositPlan.length || hasUnknownPayer
                    ? "確定分の入金は不要です。"
                    : "未精算なし"}
                </p>
              )}
              {depositPlan.length > 0 && (
                <ul className="settlement-deposit-plan" aria-label="共用口座への入金の目安">
                  {depositPlan.map(({ memberId, memberName, amountYen, pendingYen }) => (
                    <li key={memberId}>
                      <div className="settlement-plan-deposit">
                        <p className="settlement-plan-title">
                          {amountYen > 0
                            ? `${memberName}が共用口座へ入金`
                            : `${memberName}の共用口座への入金見込み`}
                        </p>
                        <dl className="settlement-plan-amounts">
                          <div>
                            <dt>確定分</dt>
                            <dd>{formatSettlementYen(amountYen)}</dd>
                          </div>
                          {pendingYen !== null && (
                            <div className="settlement-plan-outlook">
                              <dt>未確認分を含む</dt>
                              <dd>{formatSettlementYen(pendingYen)}</dd>
                            </div>
                          )}
                        </dl>
                      </div>
                      {amountYen > 0 && canOpenDeposit(memberId, amountYen) && (
                        <button
                          type="button"
                          className="button button-primary"
                          disabled={pending}
                          aria-label={`${memberName}の入金を記録`}
                          onClick={(event) =>
                            onOpenDeposit(memberId, amountYen, event.currentTarget)
                          }
                        >
                          入金を記録
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
              )}
              {hasPendingEstimate && (
                <Link
                  className="text-button settlement-review-link"
                  to="/households/$householdId/ledger"
                  params={{ householdId }}
                  search={{ reviewStatusFilter: "PENDING" }}
                >
                  確認待ちの会計を見る
                </Link>
              )}
            </>
          ) : directions?.personal.length ? (
            <DirectionRows
              label={directions.isProposal ? "メンバー間の送金案" : "メンバー間の未精算額"}
              rows={directions.personal}
            />
          ) : outstanding.members.some(({ netYen }) => netYen !== 0) ? (
            <ul className="settlement-members" aria-label="メンバー別の未精算額">
              {outstanding.members.map(({ memberId, memberName, netYen }) => (
                <li key={memberId} className="settlement-outstanding-row">
                  <b>{memberName || "元メンバー"}</b>
                  <DirectionalAmount amountYen={netYen} />
                </li>
              ))}
            </ul>
          ) : (
            <p className="settlement-known-label">
              {hasUnknownPayer ? "確認済みの取引に未精算額なし" : "未精算なし"}
            </p>
          )}
          {sharedDestination === "multiple" && (
            <p className="settlement-known-label">
              共用口座が複数あるため、入金先は自動で選びません。
            </p>
          )}
          {(sharedDestination !== "unrecorded" || hasUnknownPayer) && (
            <dl className="settlement-reference-amounts">
              {sharedDestination !== "unrecorded" && (
                <div>
                  <dt>
                    {outstanding.sharedCarryYen < 0
                      ? "共用口座の不足（記録上）"
                      : "共用口座の残り（記録上）"}
                  </dt>
                  <dd>{formatSettlementYen(Math.abs(outstanding.sharedCarryYen))}</dd>
                </div>
              )}
              {hasUnknownPayer && (
                <div>
                  <dt>
                    <Link
                      to="/households/$householdId/ledger"
                      params={{ householdId }}
                      search={{ payerFilter: "UNKNOWN" }}
                    >
                      <span>支払い元が未確認の会計</span>
                      <small>精算対象外</small>
                    </Link>
                  </dt>
                  <dd>{formatSettlementYen(outstanding.unknownPayerYen)}</dd>
                </div>
              )}
            </dl>
          )}
          {(directPaymentPlan.length > 0 || (shared && credits.length > 0)) && (
            <div className="settlement-summary-details">
              {directPaymentPlan.length > 0 && (
                <details>
                  <summary className="settlement-summary-disclosure">
                    <span>個人へ直接送金する場合</span>
                    <ChevronDown size={16} aria-hidden="true" />
                  </summary>
                  <div className="settlement-summary-detail">
                    <p>共用口座への入金案と、こちらの送金案のどちらかを選べます。</p>
                    <DirectionRows label="入金に代わる送金先と金額" rows={directPaymentPlan} />
                  </div>
                </details>
              )}
              {shared && credits.length > 0 && (
                <details>
                  <summary className="settlement-summary-disclosure">
                    <span>負担より多く支払った額</span>
                    <ChevronDown size={16} aria-hidden="true" />
                  </summary>
                  <div className="settlement-summary-detail">
                    <p>立替・入金・精算送金を含む差額です。</p>
                    <ul className="settlement-members">
                      {credits.map(({ memberId, memberName, netYen }) => (
                        <li key={memberId} className="settlement-outstanding-row">
                          <b>{memberName || "元メンバー"}</b>
                          <b className="settlement-number">{formatSettlementYen(netYen)}</b>
                        </li>
                      ))}
                    </ul>
                  </div>
                </details>
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}
