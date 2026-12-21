import { useRef, useState } from "react";

import type { Household, Purchase } from "../../../shared/api";
import type { LedgerSearch } from "../model/ledger-search";
import type { LedgerSelectionProps } from "../model/ledger-selection-mode";

import { categoryOptions } from "../../../entities/household";
import { purchaseOccurredAtLabel } from "../../../entities/purchase";
import { formatYen } from "../../../shared/lib";
import { useLedgerItemBulkEdit } from "../model/ledger-item-bulk-edit";
import { purchaseReviewLabel } from "../model/purchase-row-summary";
import { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";
import { LedgerEditFeedback } from "./ledger-edit-feedback";
import { LedgerEditSurface } from "./ledger-edit-surface";
import { LedgerItemBurden } from "./ledger-item-burden";
import { PurchaseItemEditor } from "./purchase-item-editor";

type LedgerItemBulkEditState = ReturnType<typeof useLedgerItemBulkEdit>;
type PurchaseEditorState = ReturnType<typeof useLedgerPurchaseEditor>;

export function LedgerItemsList({
  household,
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
  updateFilters,
  setHighlightedEvidenceItem,
}: {
  household: Household;
  purchases: Purchase[];
  editor: PurchaseEditorState;
  bulkEdit: LedgerItemBulkEditState;
  loadingMore: boolean;
  moreError: string;
  hasNextPage: boolean;
  filtersActive: boolean;
  onClearFilters: () => void;
  onAdd: () => void;
  updateFilters: (updates: Partial<LedgerSearch>) => void;
  setHighlightedEvidenceItem: (itemId: string | null) => void;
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
      tabIndex={-1}
      className={
        filteredItems.length === 0 && itemCoverageComplete ? "ledger-list" : "panel ledger-list"
      }
    >
      {filteredItems.length === 0 && itemCoverageComplete ? (
        <div className="panel empty-state">
          <p>品目が見つかりません</p>
          {filtersActive ? (
            <button className="button button-soft" type="button" onClick={onClearFilters}>
              絞り込みを解除
            </button>
          ) : (
            <button className="button button-primary" type="button" onClick={onAdd}>
              買い物を追加
            </button>
          )}
        </div>
      ) : filteredItems.length === 0 ? (
        <div className="skeleton-list">
          <i />
          <i />
          <i />
        </div>
      ) : (
        filteredItems.map(({ purchase, item }) => (
          <div className="ledger-entry" key={item.id}>
            <div className="ledger-item-row" data-selecting={selecting || undefined}>
              {selecting && selectableIds.has(item.id) && (
                <label className="ledger-item-select-control">
                  <input
                    type="checkbox"
                    aria-label={`${item.name}を選択`}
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
              <div className="purchase-description">
                <b>{item.name}</b>
                <span>
                  {purchase.merchant || "店舗未入力"} ·{" "}
                  {purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)} ·{" "}
                  {categories.find((category) => category.id === item.categoryId)?.label ??
                    "未分類"}
                  {item.tags.length > 0 && ` · ${item.tags.map((tag) => tag.name).join("・")}`}
                  {" · "}
                  {purchaseReviewLabel(purchase.reviewStatus)}
                </span>
                <LedgerItemBurden
                  item={item}
                  members={household.members}
                  usesMemberBurden={Boolean(purchase.payer)}
                  recorded={Boolean(purchase.effectiveSettlement)}
                />
              </div>
              <div className="purchase-meta">
                <b>{formatYen(item.amountYen)}</b>
                {purchase.totalYen !== item.amountYen && (
                  <span>会計 {formatYen(purchase.totalYen)}</span>
                )}
              </div>
              <div className="ledger-item-row-actions">
                {!purchase.payer && (
                  <button
                    className="text-button"
                    type="button"
                    disabled={
                      editing !== null ||
                      correctionTarget !== null ||
                      purchase.status === "CLOSED" ||
                      purchase.reviewStatus === "REJECTED"
                    }
                    onClick={(event) => {
                      editTrigger.current = event.currentTarget;
                      setEditingItem(item.id);
                      startEditing(purchase, item.id);
                    }}
                  >
                    品目を編集
                  </button>
                )}
                <button
                  className="text-button"
                  type="button"
                  disabled={editing !== null}
                  onClick={() => {
                    updateFilters({
                      recordMode: "purchases",
                      viewMode: "purchases",
                      purchaseId: purchase.id,
                    });
                    setHighlightedEvidenceItem(item.id);
                  }}
                >
                  購入を開く
                </button>
              </div>
            </div>
          </div>
        ))
      )}
    </section>
  );
}
