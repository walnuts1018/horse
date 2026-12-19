import type { Ref } from "react";

import { ChevronDown, ChevronRight, Paperclip } from "lucide-react";

import type { Household, Purchase } from "../../../shared/api";

import { purchaseOccurredAtLabel } from "../../../entities/purchase";
import { purchaseReviewLabel, purchaseRowSummary } from "../model/purchase-row-summary";

export function PurchaseOverview({
  purchase,
  members,
  amount,
  expanded,
  detailsId,
  selecting,
  selection,
  onToggle,
  toggleRef,
}: {
  purchase: Purchase;
  members: Household["members"];
  amount: string;
  expanded: boolean;
  detailsId: string;
  selecting: boolean;
  selection?: { checked: boolean; disabled: boolean; onChange: (withRange: boolean) => void };
  onToggle: () => void;
  toggleRef?: Ref<HTMLButtonElement>;
}) {
  const merchant = purchase.merchant || "店舗未入力";
  const state = purchaseReviewLabel(purchase.reviewStatus);
  const { payer, shares, reasons, evidence } = purchaseRowSummary(purchase, members);
  const Chevron = expanded ? ChevronDown : ChevronRight;

  return (
    <div
      className="purchase-overview"
      data-selecting={selecting || undefined}
      data-selected={selection?.checked || undefined}
    >
      {selection && (
        <label className="purchase-select-control">
          <input
            type="checkbox"
            aria-label={`${merchant}の購入を選択`}
            checked={selection.checked}
            disabled={selection.disabled}
            onChange={(event) =>
              selection.onChange(
                event.nativeEvent instanceof MouseEvent && event.nativeEvent.shiftKey,
              )
            }
          />
        </label>
      )}
      <button
        ref={toggleRef}
        className="purchase-overview-toggle"
        type="button"
        aria-expanded={expanded}
        aria-controls={expanded ? detailsId : undefined}
        onClick={onToggle}
      >
        <span className="purchase-overview-summary">
          <strong title={merchant}>{merchant}</strong>
          <span>{purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)}</span>
        </span>
        <span className="purchase-overview-value">
          <strong>{amount}</strong>
          <span data-review-status={purchase.reviewStatus}>{state}</span>
        </span>
        <Chevron aria-hidden size={16} />
        <span className="purchase-overview-facts">
          <span>
            支払い <b>{payer}</b>
          </span>
          <span className="purchase-overview-shares">
            負担 {shares.length ? shares.join(" · ") : "なし"}
          </span>
          <span className="purchase-overview-evidence">
            {purchase.hasEvidence && <Paperclip aria-hidden="true" size={13} />}
            {evidence}
          </span>
          {reasons.length > 0 && (
            <span className="purchase-overview-reasons">{reasons.join(" · ")}</span>
          )}
        </span>
      </button>
    </div>
  );
}
