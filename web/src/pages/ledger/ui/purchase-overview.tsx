import type { ReactNode, Ref } from "react";

import { ChevronDown, ChevronRight, Paperclip } from "lucide-react";

import type { Household, Purchase } from "../../../shared/api";

import { purchaseOccurredAtLabel } from "../../../entities/purchase";
import { formatYen } from "../../../shared/lib";
import {
  purchaseHeading,
  purchaseReviewLabel,
  purchaseRowSummary,
} from "../model/purchase-row-summary";

export function PurchaseOverview({
  purchase,
  members,
  expanded,
  detailsId,
  selecting,
  selection,
  action,
  onToggle,
  toggleRef,
}: {
  purchase: Purchase;
  members: Household["members"];
  expanded: boolean;
  detailsId: string;
  selecting: boolean;
  selection?: { checked: boolean; disabled: boolean; onChange: (withRange: boolean) => void };
  action?: ReactNode;
  onToggle: () => void;
  toggleRef?: Ref<HTMLButtonElement>;
}) {
  const heading = purchaseHeading(purchase);
  const cancelled = new Set(
    purchase.recordedAdjustments?.flatMap(({ cancelledItemId }) =>
      cancelledItemId ? [cancelledItemId] : [],
    ),
  );
  const allItemsCancelled =
    purchase.items.length > 0 && purchase.items.every(({ id }) => cancelled.has(id));
  const state = allItemsCancelled ? "取消済み" : purchaseReviewLabel(purchase.reviewStatus);
  const { payer, shares, reasons, evidence, totalYen } = purchaseRowSummary(purchase, members);
  const Chevron = expanded ? ChevronDown : ChevronRight;

  return (
    <div
      className="purchase-overview"
      data-selecting={selecting || undefined}
      data-selected={selection?.checked || undefined}
      data-has-action={Boolean(action) || undefined}
    >
      {selection && (
        <label className="purchase-select-control">
          <input
            type="checkbox"
            aria-label={`${heading}・${purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)}・${formatYen(totalYen)}を選択`}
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
          <strong>{heading}</strong>
          <time dateTime={purchase.occurredAt}>
            {purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)}
          </time>
        </span>
        <span className="purchase-overview-value">
          <strong>{formatYen(totalYen)}</strong>
          <span data-review-status={allItemsCancelled ? "CANCELLED" : purchase.reviewStatus}>
            {state}
          </span>
        </span>
        <Chevron aria-hidden size={16} />
        <span className="purchase-overview-facts">
          <span>
            支払い <b>{payer}</b>
          </span>
          <span className="purchase-overview-shares">
            <span>負担</span>
            {shares.length ? shares.map(({ id, label }) => <b key={id}>{label}</b>) : <b>なし</b>}
          </span>
          {evidence && (
            <span className="purchase-overview-evidence">
              <Paperclip aria-hidden="true" size={13} />
              {evidence}
            </span>
          )}
          {reasons.length > 0 && (
            <span className="purchase-overview-reasons">{reasons.join(" · ")}</span>
          )}
        </span>
      </button>
      {action && <div className="purchase-overview-action">{action}</div>}
    </div>
  );
}

export function PurchaseOriginalAllocation({
  purchase,
  members,
}: {
  purchase: Purchase;
  members: Household["members"];
}) {
  if (purchase.reviewStatus !== "CONFIRMED" || !purchase.recordedAdjustments?.length) return null;
  const { original } = purchaseRowSummary(purchase, members);
  if (!original) return null;
  return (
    <p className="purchase-overview-facts">
      <span>登録時の支払い {original.payer}</span>
      <span>
        登録時の負担{" "}
        {original.shares.length ? original.shares.map(({ label }) => label).join(" · ") : "なし"}
      </span>
      <span>登録時の合計 {formatYen(original.totalYen)}</span>
    </p>
  );
}
