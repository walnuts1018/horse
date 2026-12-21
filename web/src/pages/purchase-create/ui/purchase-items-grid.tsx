import { X } from "lucide-react";
import { useRef, type KeyboardEvent, type RefObject } from "react";

import type { CategoryOption } from "../../../entities/household";
import type { CategoryColors, Household } from "../../../shared/api";
import type { PurchaseDraftItem } from "../../../shared/lib";
import type { PurchaseItemTextField } from "../model/use-purchase-item-rows";

import { CategoryColorSelect } from "../../../shared/ui";
import {
  invalidPurchaseItemField,
  normalizeYenDigits,
  togglePurchaseAmountSign,
} from "../model/purchase-item-input";
import { EditPurchaseItemAllocations } from "./edit-purchase-item-allocations";
import {
  MemberAllocationEditor,
  type MemberAllocationPresentation,
} from "./purchase-recording-fields";

import styles from "./edit-purchase-items.module.css";

export function PurchaseItemsGrid({
  items,
  validate,
  copiedPrices,
  household,
  allocationDefaultsForItem,
  memberAllocation,
  enabledCategories,
  categoryColors,
  classNames,
  selectedKeys,
  mobileSelectionMode,
  gridRef,
  onKeyDown,
  onSelectionChange,
  onPatch,
  onTextEditEnd,
  onRemove,
}: {
  items: PurchaseDraftItem[];
  validate: boolean;
  copiedPrices: ReadonlyMap<string, { amount: string; occurredAt: string }>;
  household: Household;
  allocationDefaultsForItem: (item: PurchaseDraftItem) => {
    allocations: PurchaseDraftItem["allocations"];
    label: string;
  };
  memberAllocation?: MemberAllocationPresentation;
  enabledCategories: CategoryOption[];
  categoryColors?: CategoryColors;
  classNames: { itemTable?: string; itemList?: string };
  selectedKeys: ReadonlySet<string>;
  mobileSelectionMode: boolean;
  gridRef: RefObject<HTMLDivElement | null>;
  onKeyDown: (
    event: KeyboardEvent<HTMLInputElement>,
    row: number,
    column: "name" | "amount",
  ) => void;
  onSelectionChange: (key: string, shiftKey: boolean) => void;
  onPatch: (
    key: string,
    patch: Partial<PurchaseDraftItem>,
    editingField?: PurchaseItemTextField,
  ) => void;
  onTextEditEnd: () => void;
  onRemove: (key: string) => void;
}) {
  const selectionShiftKey = useRef(false);
  const editField = (key: string, field: PurchaseItemTextField, value: string) =>
    onPatch(key, { [field]: value }, field);

  return (
    <>
      <div className={`item-table-head ${classNames.itemTable}`} hidden={items.length === 0}>
        <span>品名</span>
        <span>金額</span>
        <span>カテゴリ</span>
        <span>負担</span>
        <span />
      </div>
      <div
        className={`item-list ${classNames.itemList} ${styles.itemList}${mobileSelectionMode ? ` ${styles.mobileSelectionMode}` : ""}`}
        ref={gridRef}
      >
        {items.map((item, index) => {
          const copiedPrice = copiedPrices.get(item.key);
          const invalid = validate ? invalidPurchaseItemField(item) : null;
          const errorId = `purchase-item-error-${item.key}`;
          const allocationDefaults = allocationDefaultsForItem(item);
          return (
            <div className={`item-entry ${styles.itemEntry}`} key={item.key}>
              {copiedPrice?.amount === item.amount && (
                <span className={styles.copiedPrice}>
                  前回価格 ·{" "}
                  {new Date(copiedPrice.occurredAt).toLocaleDateString("ja-JP", {
                    timeZone: "Asia/Tokyo",
                  })}
                </span>
              )}
              <div className="item-edit-row">
                <span className={`item-index ${styles.itemIndex}`}>
                  <label className={styles.selectionCheckTarget}>
                    <input
                      className={styles.selectionCheckbox}
                      type="checkbox"
                      aria-label={`${item.name || "品目"}を選択`}
                      checked={selectedKeys.has(item.key)}
                      onClick={(event) => {
                        selectionShiftKey.current = event.shiftKey;
                      }}
                      onChange={() => {
                        onSelectionChange(item.key, selectionShiftKey.current);
                        selectionShiftKey.current = false;
                      }}
                    />
                  </label>
                  <span>{String(index + 1).padStart(2, "0")}</span>
                </span>
                <input
                  className={styles.selectionName}
                  aria-label="品名"
                  aria-invalid={invalid === "name"}
                  aria-describedby={invalid === "name" ? errorId : undefined}
                  data-grid-row={index}
                  data-grid-column="name"
                  value={item.name}
                  onChange={(event) => editField(item.key, "name", event.target.value)}
                  onBlur={onTextEditEnd}
                  onKeyDown={(event) => onKeyDown(event, index, "name")}
                />
                <div className="yen-input">
                  <button
                    type="button"
                    className="purchase-amount-sign"
                    aria-label={`${item.name || "品目"}の金額の正負を切り替える`}
                    onClick={() =>
                      onPatch(item.key, { amount: togglePurchaseAmountSign(item.amount) })
                    }
                  >
                    ±
                  </button>
                  <input
                    aria-label="金額"
                    aria-invalid={invalid === "amount"}
                    aria-describedby={invalid === "amount" ? errorId : undefined}
                    data-grid-row={index}
                    data-grid-column="amount"
                    inputMode="numeric"
                    value={item.amount}
                    onChange={(event) =>
                      editField(item.key, "amount", normalizeYenDigits(event.target.value))
                    }
                    onBlur={onTextEditEnd}
                    onKeyDown={(event) => onKeyDown(event, index, "amount")}
                  />
                </div>
                <CategoryColorSelect
                  className={styles.selectionCategory}
                  aria-label="カテゴリ"
                  categoryId={item.categoryId}
                  colors={categoryColors}
                  onChange={(event) => onPatch(item.key, { categoryId: event.target.value })}
                >
                  <option value="">未分類</option>
                  {enabledCategories.map((category) => (
                    <option key={category.id} value={category.id}>
                      {category.label}
                    </option>
                  ))}
                </CategoryColorSelect>
                {memberAllocation ? (
                  <MemberAllocationEditor
                    title={`${item.name || "品目"}の負担割合`}
                    members={household.members}
                    allocations={item.memberAllocations}
                    amounts={[Number(item.amount)]}
                    {...memberAllocation}
                    onChange={(memberAllocations) => onPatch(item.key, { memberAllocations })}
                  />
                ) : (
                  <EditPurchaseItemAllocations
                    allocations={item.allocations}
                    defaultAllocations={allocationDefaults.allocations}
                    defaultLabel={allocationDefaults.label}
                    pools={household.pools}
                    amount={item.amount}
                    onChange={(allocations) => onPatch(item.key, { allocations })}
                  />
                )}
                <button
                  type="button"
                  className="row-remove"
                  data-item-remove=""
                  aria-label={`${item.name || "品目"}を削除`}
                  onClick={() => onRemove(item.key)}
                >
                  <X size={15} />
                </button>
              </div>
              {invalid && (
                <p className={styles.gridError} id={errorId} role="alert">
                  {invalid === "name" ? "品名は1〜240文字" : "金額は整数円"}
                </p>
              )}
              <details className="item-measure-details">
                <summary>数量</summary>
                <label>
                  数量
                  <input
                    aria-label={`${item.name}の数量`}
                    value={item.quantity ?? ""}
                    onChange={(event) => editField(item.key, "quantity", event.target.value)}
                    onBlur={onTextEditEnd}
                    placeholder="1、1/2"
                  />
                </label>
                <label>
                  単位
                  <input
                    aria-label={`${item.name}の数量単位`}
                    value={item.quantityUnit ?? ""}
                    onChange={(event) => editField(item.key, "quantityUnit", event.target.value)}
                    onBlur={onTextEditEnd}
                    placeholder="個、g、ml"
                    maxLength={32}
                  />
                </label>
              </details>
            </div>
          );
        })}
      </div>
    </>
  );
}
