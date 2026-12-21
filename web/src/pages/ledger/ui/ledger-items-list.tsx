import { ChevronRight, Pencil } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import type { CategoryColors, Household, Purchase } from "../../../shared/api";
import type { LedgerSelectionProps } from "../model/ledger-selection-mode";

import { categoryOptions } from "../../../entities/household";
import { purchaseOccurredAtLabel } from "../../../entities/purchase";
import { formatYen } from "../../../shared/lib";
import { CategoryColorLabel } from "../../../shared/ui";
import { useLedgerItemBulkEdit } from "../model/ledger-item-bulk-edit";
import { purchaseHeading, purchaseReviewLabel } from "../model/purchase-row-summary";
import { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";
import { LedgerEditFeedback } from "./ledger-edit-feedback";
import { LedgerEditSurface } from "./ledger-edit-surface";
import { LedgerEmptyState } from "./ledger-empty-state";
import { LedgerItemBurden } from "./ledger-item-burden";
import { PurchaseItemEditor } from "./purchase-item-editor";

type LedgerItemBulkEditState = ReturnType<typeof useLedgerItemBulkEdit>;
type PurchaseEditorState = ReturnType<typeof useLedgerPurchaseEditor>;

export function LedgerItemsList({
  household,
  categoryColors,
  purchases,
  editor,
  bulkEdit,
  selectionMode,
  loadingMore,
  moreError,
  hasNextPage,
  filtersActive,
  onClearFilters,
  onAdd,
  onOpenItemPurchase,
  onClearSearch,
  search,
  returnItem,
  onReturnHandled,
}: {
  household: Household;
  categoryColors?: CategoryColors;
  purchases: Purchase[];
  editor: PurchaseEditorState;
  bulkEdit: LedgerItemBulkEditState;
  loadingMore: boolean;
  moreError: string;
  hasNextPage: boolean;
  filtersActive: boolean;
  onClearFilters: () => void;
  onAdd: () => void;
  onOpenItemPurchase: (purchaseId: string, itemId: string) => void;
  onClearSearch: () => void;
  search: string;
  returnItem?: string;
  onReturnHandled: () => void;
} & LedgerSelectionProps) {
  const categories = categoryOptions(household.categories);
  const [editingItem, setEditingItem] = useState<string | null>(null);
  const editTrigger = useRef<HTMLButtonElement>(null);
  const listRegion = useRef<HTMLElement>(null);
  const finalFocus = () =>
    editTrigger.current?.isConnected ? editTrigger.current : listRegion.current;
  const filteredItems = purchases.flatMap((purchase) =>
    purchase.items.map((item) => ({ purchase, item })),
  );
  const itemCoverageComplete = !loadingMore && !hasNextPage && !moreError;
  useLayoutEffect(() => {
    if (!returnItem) return;
    const action = [
      ...(listRegion.current?.querySelectorAll<HTMLButtonElement>("[data-item-id]") ?? []),
    ].find((entry) => entry.dataset.itemId === returnItem);
    (action ?? listRegion.current)?.focus();
    onReturnHandled();
  }, [listRegion, onReturnHandled, returnItem]);
  const {
    catalog,
    correctionTarget,
    editing,
    itemDrafts,
    itemUndo,
    purchaseSaveState,
    cancelEditing,
    savePurchase,
    startEditing,
    undoItemFields,
    updateItemDraft,
  } = editor;
  const { pending: bulkPending, selectedItems, toggleSelection } = bulkEdit;
  const selectableIds = bulkEdit.selectionModes;
  const visibleIds = [...selectableIds.keys()];
  const selecting = selectionMode?.kind === "items";
  return (
    <section
      ref={listRegion}
      aria-label="品目一覧"
      tabIndex={-1}
      className={
        filteredItems.length === 0 && itemCoverageComplete ? "ledger-list" : "panel ledger-list"
      }
    >
      {filteredItems.length === 0 && itemCoverageComplete ? (
        <LedgerEmptyState
          noun="品目"
          search={search}
          hasFilters={filtersActive}
          onClearSearch={onClearSearch}
          onClearFilters={onClearFilters}
          onAdd={onAdd}
        />
      ) : filteredItems.length === 0 ? (
        <div className="skeleton-list">
          <i />
          <i />
          <i />
        </div>
      ) : (
        filteredItems.map(({ purchase, item }) => (
          <div className="ledger-entry" key={item.id}>
            <div
              className="ledger-item-row"
              data-selecting={selecting || undefined}
              data-selected={selectedItems.has(item.id) || undefined}
            >
              {selecting && selectableIds.has(item.id) && (
                <label className="ledger-item-select-control">
                  <input
                    type="checkbox"
                    aria-label={`${item.name}・${purchaseHeading(purchase)}・${formatYen(item.amountYen)}を選択`}
                    checked={selectedItems.has(item.id)}
                    onChange={(event) =>
                      toggleSelection(
                        "items",
                        visibleIds,
                        item.id,
                        selectionMode.range ||
                          (event.nativeEvent instanceof MouseEvent && event.nativeEvent.shiftKey),
                      )
                    }
                    disabled={bulkPending || editing === purchase.id}
                  />
                </label>
              )}
              {editingItem === item.id && (
                <LedgerEditSurface
                  title={`${item.name}を編集`}
                  open={editing === purchase.id}
                  busy={purchaseSaveState === "saving"}
                  dirty={purchaseSaveState === "unsaved" || purchaseSaveState === "conflict"}
                  finalFocus={finalFocus}
                  requestClose={cancelEditing}
                  onClosed={() =>
                    setEditingItem((current) => (current === item.id ? null : current))
                  }
                >
                  <LedgerEditFeedback editor={editor} />
                  {itemDrafts[item.id] && (
                    <div className="ledger-item-inline-editor">
                      <PurchaseItemEditor
                        item={item}
                        draft={itemDrafts[item.id]}
                        household={household}
                        merchant={purchase.merchant}
                        catalog={catalog}
                        onChange={(updates) => updateItemDraft(item.id, updates)}
                      />
                      <div className="ledger-item-edit-actions">
                        <output
                          className={`purchase-edit-status purchase-edit-status-${purchaseSaveState}`}
                          aria-live="polite"
                        >
                          {purchaseSaveState === "saving"
                            ? "保存中"
                            : purchaseSaveState === "conflict"
                              ? "競合があります"
                              : purchaseSaveState === "unsaved"
                                ? "未保存"
                                : "保存済み"}
                        </output>
                        <button
                          className="button button-soft"
                          type="button"
                          disabled={purchaseSaveState === "saving"}
                          onClick={() => void cancelEditing()}
                        >
                          編集を終了
                        </button>
                        {itemUndo && (
                          <button
                            className="button button-soft"
                            type="button"
                            disabled={purchaseSaveState !== "saved"}
                            onClick={() => void undoItemFields()}
                          >
                            元に戻す
                          </button>
                        )}
                        <button
                          className="button button-primary"
                          type="button"
                          disabled={purchaseSaveState !== "unsaved"}
                          onClick={() => void savePurchase(purchase)}
                        >
                          変更を保存
                        </button>
                      </div>
                    </div>
                  )}
                </LedgerEditSurface>
              )}
              <button
                className="ledger-item-open"
                data-item-id={item.id}
                type="button"
                aria-label={`${item.name}の会計を開く`}
                aria-describedby={`ledger-item-amount-${item.id}`}
                disabled={editing !== null}
                onClick={() => onOpenItemPurchase(purchase.id, item.id)}
              >
                <strong>{item.name}</strong>
                <span className="ledger-item-amount" id={`ledger-item-amount-${item.id}`}>
                  {formatYen(item.amountYen)}
                </span>
                <ChevronRight aria-hidden="true" size={16} />
              </button>
              <div className="ledger-item-description">
                <span className="ledger-item-context">
                  {purchase.merchant && <span>{purchase.merchant}</span>}
                  <time dateTime={purchase.occurredAt}>
                    {purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)}
                  </time>
                  <CategoryColorLabel
                    categoryId={item.categoryId}
                    colors={categoryColors}
                    label={categories.find(({ id }) => id === item.categoryId)?.label ?? "未分類"}
                  />
                  {purchase.reviewStatus !== "CONFIRMED" && (
                    <span data-review-status={purchase.reviewStatus}>
                      {purchaseReviewLabel(purchase.reviewStatus)}
                    </span>
                  )}
                </span>
                {item.tags.length > 0 && (
                  <span className="item-tag-list">
                    {item.tags.map(({ id, name }) => (
                      <span key={id}>{name}</span>
                    ))}
                  </span>
                )}
                <LedgerItemBurden
                  item={item}
                  members={household.members}
                  usesMemberBurden={Boolean(purchase.payer)}
                  recorded={Boolean(purchase.recordedAdjustments?.length)}
                />
              </div>
              {!purchase.payer &&
                purchase.status !== "CLOSED" &&
                purchase.reviewStatus !== "REJECTED" && (
                  <button
                    className="icon-button ledger-item-edit"
                    type="button"
                    aria-label={`${item.name}を編集`}
                    disabled={editing !== null || correctionTarget !== null}
                    onClick={(event) => {
                      editTrigger.current = event.currentTarget;
                      setEditingItem(item.id);
                      startEditing(purchase, item.id);
                    }}
                  >
                    <Pencil aria-hidden="true" size={16} />
                  </button>
                )}
            </div>
          </div>
        ))
      )}
    </section>
  );
}
