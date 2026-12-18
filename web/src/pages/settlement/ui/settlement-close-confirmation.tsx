import type { OpenSettlement } from "../../../shared/api";

import { ConfirmDialog } from "../../../shared/ui/confirm-dialog";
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
    <ConfirmDialog
      open
      onOpenChange={(open) => {
        if (!open && !pending) onClose();
      }}
      title={`${periodLabel}分を確定`}
      description="この操作は取り消せません。メンバーごとの確定金額を確認してください。"
      confirmLabel={pending ? "確定中…" : "月を締める"}
      tone="danger"
      confirmDisabled={pending}
      cancelDisabled={pending}
      onConfirm={onConfirm}
    >
      <div className="settlement-close-lines">
        {settlement.lines.map((line) => (
          <div className="settlement-close-line" key={line.memberId}>
            <span>{line.memberName}</span>
            <b>{formatSettlementYen(line.amountDueYen)}</b>
          </div>
        ))}
        <div className="settlement-close-line">
          <span>合計</span>
          <b>{formatSettlementYen(totalDue)}</b>
        </div>
      </div>
    </ConfirmDialog>
  );
}
