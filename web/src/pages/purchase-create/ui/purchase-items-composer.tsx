import type { ReactNode, Ref } from "react";

import type { Household, Purchase } from "../../../shared/api";
import type { PurchaseItemsValue } from "../model/purchase-items";
import type { MemberAllocationPresentation } from "./purchase-recording-fields";

import { formatYen } from "../../../shared/lib";
import { EditPurchaseItems, type EditPurchaseItemsCommands } from "./edit-purchase-items";

export function PurchaseItemsComposer({
  householdId,
  merchant,
  copiedPurchase,
  household,
  history,
  value,
  commandsRef,
  itemTotal,
  itemActions,
  memberAllocation,
  classNames,
  onChange,
  onDirty,
  onHistoryAvailabilityChange,
  children,
  details,
}: {
  householdId: string;
  merchant: string;
  copiedPurchase: Purchase | null;
  household: Household;
  history: Purchase[];
  value: PurchaseItemsValue;
  commandsRef: Ref<EditPurchaseItemsCommands>;
  itemTotal: number;
  itemActions: ReactNode;
  memberAllocation?: MemberAllocationPresentation;
  classNames: {
    items?: string;
    itemHeading?: string;
    itemTable?: string;
    itemList?: string;
    entryForm?: string;
    entryHint?: string;
    entryInputTarget?: string;
    bottom?: string;
  };
  onChange: (value: PurchaseItemsValue) => void;
  onDirty: () => void;
  onHistoryAvailabilityChange: (availability: { undo: boolean; redo: boolean }) => void;
  children: ReactNode;
  details: ReactNode;
}) {
  const hasAmounts =
    value.items.length > 0 || (value.itemName.trim() !== "" && /^-?\d+$/.test(value.itemAmount));
  return (
    <>
      <section className={`panel item-entry-panel ${classNames.items}`}>
        <EditPurchaseItems
          householdId={householdId}
          merchant={merchant}
          copiedPurchase={copiedPurchase}
          household={household}
          history={history}
          value={value}
          commandsRef={commandsRef}
          itemActions={itemActions}
          memberAllocation={memberAllocation}
          classNames={{
            itemHeading: classNames.itemHeading,
            itemTable: classNames.itemTable,
            itemList: classNames.itemList,
            entryForm: classNames.entryForm,
            entryHint: classNames.entryHint,
            entryInputTarget: classNames.entryInputTarget,
          }}
          onChange={onChange}
          onDirty={onDirty}
          onHistoryAvailabilityChange={onHistoryAvailabilityChange}
        />
      </section>
      {details}
      <div className={`composer-bottom ${classNames.bottom}`}>
        <div className="total-label">
          合計 <strong>{hasAmounts ? formatYen(itemTotal) : "—"}</strong>
        </div>
        <div className="composer-actions">{children}</div>
      </div>
    </>
  );
}
