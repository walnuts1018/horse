import type { OpenSettlement } from "../../../shared/api";

import { formatSettlementYen, settlementPeriodLabel } from "../model/settlement-view";

export function SettlementCloseConfirmation({
  settlement,
  period,
  totalDue,
  pending,
  onClose,
  onConfirm,
}: {
  settlement: OpenSettlement;
  period: string;
  totalDue: number;
  pending: boolean;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const periodLabel = settlementPeriodLabel(period);

  return (
    <section className="panel settlement-close-confirmation" aria-labelledby="close-heading">
      <div className="panel-heading">
        <h2 id="close-heading">{periodLabel}分の確定</h2>
        <b>{formatSettlementYen(totalDue)}</b>
      </div>
      {settlement.lines.map((line) => (
        <div className="settlement-close-line" key={line.memberId}>
          <span>{line.memberName}</span>
          <b>{formatSettlementYen(line.amountDueYen)}</b>
        </div>
      ))}
      <div className="settlement-actions">
        <button className="button button-soft" type="button" disabled={pending} onClick={onClose}>
          戻る
        </button>
        <button
          className="button button-primary"
          type="button"
          disabled={pending}
          onClick={onConfirm}
        >
          確定
        </button>
      </div>
    </section>
  );
}
