import type { Ref } from "react";

import { ChevronDown, ChevronRight } from "lucide-react";

import type { Purchase } from "../../../shared/api";

import { purchaseOccurredAtLabel } from "../../../entities/purchase";

export function PurchaseOverview({
  purchase,
  amount,
  expanded,
  detailsId,
  selected,
  selectionDisabled,
  onSelect,
  onToggle,
  toggleRef,
}: {
  purchase: Purchase;
  amount: string;
  expanded: boolean;
  detailsId: string;
  selected: boolean;
  selectionDisabled: boolean;
  onSelect: (withRange: boolean) => void;
  onToggle: () => void;
  toggleRef?: Ref<HTMLButtonElement>;
}) {
  const merchant = purchase.merchant || "店舗未入力";
  const state =
    purchase.reviewStatus === "REJECTED"
      ? "却下済み"
      : purchase.reviewStatus === "PENDING"
        ? "未確認"
        : purchase.status === "CLOSED"
          ? "締め済み"
          : purchase.status === "DRAFT"
            ? "下書き"
            : "";
  const Chevron = expanded ? ChevronDown : ChevronRight;

  return (
    <div className="purchase-overview" data-selected={selected || undefined}>
      <label className="purchase-select-control">
        <input
          type="checkbox"
          aria-label={`${merchant}の購入を選択`}
          checked={selected}
          disabled={selectionDisabled}
          onChange={(event) =>
            onSelect(event.nativeEvent instanceof MouseEvent && event.nativeEvent.shiftKey)
          }
        />
      </label>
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
          <span>
            {purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)} ·{" "}
            {purchase.items.length}品目
          </span>
        </span>
        <span className="purchase-overview-value">
          <strong>{amount}</strong>
          {state && <span data-review-status={purchase.reviewStatus}>{state}</span>}
        </span>
        <Chevron aria-hidden size={16} />
      </button>
    </div>
  );
}
