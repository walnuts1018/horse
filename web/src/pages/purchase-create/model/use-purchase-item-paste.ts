import { useCallback, useMemo, useRef, useState, type ClipboardEvent } from "react";

import type { CategoryOption } from "../../../entities/household";
import type { Purchase } from "../../../shared/api";
import type { PurchaseDraftItem } from "../../../shared/lib";

import {
  isPurchaseItemTable,
  parsePastedPurchaseItems,
  pasteCanAppend,
} from "./parse-pasted-purchase-items";
import { suggestedPurchaseItemCategory, type PurchaseItemsValue } from "./purchase-items";

type PasteSource = { text: string; excluded: ReadonlySet<number> };

export function usePurchaseItemPaste({
  draft,
  effectiveCategoryId,
  categoryManuallySelected,
  categories,
  history,
  isEnabledCategory,
  markDirty,
  recordUndo,
  replaceItems,
}: {
  draft: PurchaseItemsValue;
  effectiveCategoryId: string;
  categoryManuallySelected: boolean;
  categories: readonly CategoryOption[];
  history: Purchase[];
  isEnabledCategory: (id: string | null | undefined) => id is string;
  markDirty: () => void;
  recordUndo: (snapshot: { items: PurchaseDraftItem[] }) => void;
  replaceItems: (items: PurchaseDraftItem[]) => void;
}) {
  const [source, setSource] = useState<PasteSource | null>(null);
  const origin = useRef<HTMLInputElement>(null);
  const parsed = useMemo(
    () => source && parsePastedPurchaseItems(source.text, categories, source.excluded),
    [source, categories],
  );
  const resolveCategory = useCallback(
    ({ name, categoryId }: { name: string; categoryId?: string | null }) => {
      if (categoryId !== undefined) return categoryId ?? "";
      return categoryManuallySelected || draft.categoryId
        ? effectiveCategoryId
        : suggestedPurchaseItemCategory(name, "", false, history, isEnabledCategory);
    },
    [categoryManuallySelected, draft.categoryId, effectiveCategoryId, history, isEnabledCategory],
  );
  const onPaste = useCallback((event: ClipboardEvent<HTMLInputElement>) => {
    const text = event.clipboardData.getData("text/plain");
    if (!isPurchaseItemTable(text)) return;
    event.preventDefault();
    origin.current = event.currentTarget;
    setSource({ text, excluded: new Set() });
  }, []);
  const onOpenChange = (open: boolean) => {
    if (open) origin.current = null;
    setSource(open ? { text: "", excluded: new Set() } : null);
  };
  const setText = (text: string) => setSource({ text, excluded: new Set() });
  const setColumnExcluded = (column: number, excluded: boolean) => {
    setSource((current) => {
      if (!current) return null;
      const next = new Set(current.excluded);
      if (excluded) next.add(column);
      else next.delete(column);
      return { ...current, excluded: next };
    });
  };
  const append = () => {
    if (!parsed || !pasteCanAppend(parsed)) return;
    markDirty();
    recordUndo({ items: draft.items });
    replaceItems([
      ...draft.items,
      ...parsed.items.map((item) => ({
        key: crypto.randomUUID(),
        name: item.name,
        amount: item.amount,
        categoryId: resolveCategory(item),
        allocations: [],
      })),
    ]);
    setSource(null);
  };

  return {
    open: source !== null,
    text: source?.text ?? "",
    parsed,
    finalFocus: () => origin.current ?? true,
    categoryLabel: (row: { name: string; categoryId?: string | null }) =>
      categories.find(({ id }) => id === resolveCategory(row))?.label,
    onPaste,
    onOpenChange,
    setText,
    setColumnExcluded,
    append,
  };
}
