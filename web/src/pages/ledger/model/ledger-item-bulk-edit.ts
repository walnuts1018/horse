import { useCallback, useState } from "react";

import type { Purchase } from "../../../shared/api";

import {
  useBulkUpdatePurchaseItemsMutation,
  type BulkUpdatePurchaseItemsMutation$variables,
} from "../../../entities/purchase";
import { errorMessage } from "../../../shared/lib";
import { ledgerItemSelectionModes } from "./ledger-item-selection";

type LedgerItemBulkPatch = BulkUpdatePurchaseItemsMutation$variables["input"]["patch"];

type LedgerItemBulkUndo = Array<{
  itemId: string;
  baseRevision: number;
  patch: LedgerItemBulkPatch;
}>;

// 選択状態はスコープ(世帯×フィルタ)ごとに持ち、スコープが一致しない値は導出値として破棄する
type LedgerItemSelectionState = {
  scope: string;
  ids: Set<string>;
  anchor: { context: string; id: string } | null;
};

// undoとエラーは世帯ごとに持ち、世帯が一致しない値は導出値として初期値に戻す
type LedgerItemBulkSessionState = {
  householdId: string;
  undo: LedgerItemBulkUndo | null;
  error: string;
  outcome?: string;
};

const EMPTY_SELECTION_IDS = new Set<string>();

function createBulkSession(householdId: string): LedgerItemBulkSessionState {
  return { householdId, undo: null, error: "" };
}

export function useLedgerItemBulkEdit({
  householdId,
  purchases,
  selectionKey,
  refresh,
  deletePurchaseItems,
}: {
  householdId: string;
  purchases: Purchase[];
  selectionKey: string;
  refresh: () => void | Promise<void>;
  deletePurchaseItems: (variables: {
    input: {
      targets: ReadonlyArray<{ itemId: string; baseRevision: number }>;
    };
  }) => Promise<unknown>;
}) {
  const { mutate: mutateBulkUpdatePurchaseItems } = useBulkUpdatePurchaseItemsMutation();
  const selectionScope = `${householdId}\u0000${selectionKey}`;
  const [selection, setSelection] = useState<LedgerItemSelectionState>(() => ({
    scope: selectionScope,
    ids: new Set<string>(),
    anchor: null,
  }));
  const currentSelection: LedgerItemSelectionState =
    selection.scope === selectionScope
      ? selection
      : { scope: selectionScope, ids: EMPTY_SELECTION_IDS, anchor: null };
  const selectionModes = ledgerItemSelectionModes(purchases);
  const selectedItems = new Set([...currentSelection.ids].filter((id) => selectionModes.has(id)));
  const selectedRecordedItems = purchases.flatMap((purchase) =>
    purchase.items
      .filter(({ id }) => selectedItems.has(id) && selectionModes.get(id) === "recorded")
      .map((item) => ({ purchase, item })),
  );
  const canApply = selectedRecordedItems.length === 0;
  const [session, setSession] = useState<LedgerItemBulkSessionState>(() =>
    createBulkSession(householdId),
  );
  const currentSession: LedgerItemBulkSessionState =
    session.householdId === householdId ? session : createBulkSession(householdId);
  const [category, setCategory] = useState("");
  const [allocationsActive, setAllocationsActive] = useState(false);
  const [allocations, setAllocations] = useState<Record<string, string | undefined>>({});
  const [variantId, setVariantId] = useState("");
  const [name, setName] = useState("");
  const [tags, setTags] = useState<string[]>([]);
  const [tagsActive, setTagsActive] = useState(false);
  const [pending, setPending] = useState(false);

  const patchSession = (patch: Partial<LedgerItemBulkSessionState>) => {
    setSession((current) => ({
      ...(current.householdId === householdId ? current : createBulkSession(householdId)),
      ...patch,
    }));
  };
  // effectの依存配列で使われるため、世帯が変わるときだけ参照を更新する
  const setError = useCallback(
    (message: string) => {
      setSession((current) => ({
        ...(current.householdId === householdId ? current : createBulkSession(householdId)),
        error: message,
      }));
    },
    [householdId],
  );

  const clearSelection = () => {
    setSelection({ scope: selectionScope, ids: new Set<string>(), anchor: null });
  };
  const toggleSelection = (
    context: string,
    visibleIds: string[],
    id: string,
    shiftKey: boolean,
  ) => {
    if (!selectionModes.has(id)) return;
    const anchorIndex =
      shiftKey && currentSelection.anchor?.context === context
        ? visibleIds.indexOf(currentSelection.anchor.id)
        : -1;
    const targetIndex = visibleIds.indexOf(id);
    const range =
      anchorIndex >= 0 && targetIndex >= 0
        ? visibleIds.slice(
            Math.min(anchorIndex, targetIndex),
            Math.max(anchorIndex, targetIndex) + 1,
          )
        : null;
    const selectableRange = range?.filter((targetId) => selectionModes.has(targetId)) ?? null;
    const additions = (selectableRange ?? [id]).filter((targetId) => !selectedItems.has(targetId));
    if (selectedItems.size + additions.length > 100) {
      patchSession({ error: "一括操作は100品目までです" });
      return;
    }
    const next = new Set(selectedItems);
    if (selectableRange) selectableRange.forEach((targetId) => next.add(targetId));
    else if (next.has(id)) next.delete(id);
    else next.add(id);
    setSelection({
      scope: selectionScope,
      ids: next,
      anchor: range ? currentSelection.anchor : { context, id },
    });
    patchSession({ error: "" });
  };

  const apply = async () => {
    if (!canApply) return;
    if (!category && !allocationsActive && !variantId && !name.trim() && !tagsActive) return;
    const targets = purchases.flatMap((purchase) =>
      purchase.items
        .filter((item) => selectedItems.has(item.id))
        .map((item) => ({ purchase, item })),
    );
    if (!targets.length) return;
    setPending(true);
    patchSession({ error: "", undo: null });
    try {
      const patch: BulkUpdatePurchaseItemsMutation$variables["input"]["patch"] = {};
      if (category) patch.categoryId = category === "__uncategorized" ? null : category;
      if (allocationsActive)
        patch.allocations = Object.entries(allocations)
          .filter(([, weight]) => Number(weight) > 0)
          .map(([poolId, weight]) => ({ poolId, weight: Number(weight) }));
      if (variantId) patch.productVariantId = variantId === "__none" ? null : variantId;
      if (name.trim()) patch.name = name.trim();
      if (tagsActive) patch.tagIds = tags;
      const result = await mutateBulkUpdatePurchaseItems({
        input: {
          targets: targets.map(({ item }) => ({ itemId: item.id, baseRevision: item.revision })),
          patch,
        },
      });
      const undoEntries: LedgerItemBulkUndo = targets.map(({ item }) => {
        const undoPatch: LedgerItemBulkPatch = {};
        if (category) undoPatch.categoryId = item.categoryId ?? null;
        if (allocationsActive)
          undoPatch.allocations = item.allocations
            .filter((allocation) => allocation.weight > 0)
            .map(({ poolId, weight }) => ({ poolId, weight }));
        if (variantId) undoPatch.productVariantId = item.productVariantId ?? null;
        if (name.trim()) undoPatch.name = item.name;
        if (tagsActive) undoPatch.tagIds = item.tags.map((tag) => tag.id);
        return {
          itemId: item.id,
          baseRevision:
            result.bulkUpdatePurchaseItems.find((updated) => updated.id === item.id)?.revision ??
            item.revision + 1,
          patch: undoPatch,
        };
      });
      patchSession({ undo: undoEntries.length ? undoEntries : null });
      clearSelection();
      setCategory("");
      setAllocationsActive(false);
      setAllocations({});
      setVariantId("");
      setName("");
      setTags([]);
      setTagsActive(false);
      await refresh();
    } catch (reason) {
      patchSession({ error: errorMessage(reason) });
      await refresh();
    } finally {
      setPending(false);
    }
  };

  const deleteSelected = async () => {
    if (!canApply) return;
    const targets = purchases.flatMap((purchase) =>
      purchase.items
        .filter((item) => selectedItems.has(item.id))
        .map((item) => ({ itemId: item.id, baseRevision: item.revision })),
    );
    if (!targets.length || targets.length > 100) return;
    setPending(true);
    patchSession({ error: "" });
    try {
      await deletePurchaseItems({ input: { targets } });
    } catch (reason) {
      const mutationError = errorMessage(reason);
      try {
        await refresh();
        patchSession({ error: mutationError });
      } catch {
        patchSession({ error: `${mutationError}（最新の状態を再取得できませんでした）` });
      }
      setPending(false);
      return;
    }
    clearSelection();
    try {
      await refresh();
    } catch (reason) {
      patchSession({
        error: `品目は削除されましたが、一覧を更新できませんでした。${errorMessage(reason)}`,
      });
    } finally {
      setPending(false);
    }
  };

  const undoChanges = async () => {
    const undoEntries = currentSession.undo;
    if (!undoEntries?.length) return;
    setPending(true);
    patchSession({ error: "" });
    const completed = new Set<number>();
    try {
      const groups = new Map<string, Array<{ index: number; entry: LedgerItemBulkUndo[number] }>>();
      undoEntries.forEach((entry, index) => {
        const key = JSON.stringify(entry.patch);
        groups.set(key, [...(groups.get(key) ?? []), { index, entry }]);
      });
      for (const group of groups.values()) {
        const firstGroup = group[0];
        if (!firstGroup) continue;
        await mutateBulkUpdatePurchaseItems({
          input: {
            targets: group.map(({ entry: { itemId, baseRevision } }) => ({ itemId, baseRevision })),
            patch: firstGroup.entry.patch,
          },
        });
        group.forEach(({ index }) => completed.add(index));
      }
      patchSession({ undo: null });
      await refresh();
    } catch (reason) {
      patchSession({
        error: errorMessage(reason),
        undo: undoEntries.filter((_, index) => !completed.has(index)),
      });
      await refresh();
    } finally {
      setPending(false);
    }
  };

  return {
    selectedItems,
    selectionModes,
    selectedRecordedItems,
    onRecordedItemsSaved: async (count: number) => {
      clearSelection();
      patchSession({ undo: null, error: "", outcome: `${count}品目のカテゴリを変更しました。` });
      try {
        await refresh();
      } catch (cause) {
        patchSession({
          error: `変更は保存されましたが、一覧を更新できませんでした。 ${errorMessage(cause)}`,
        });
      }
    },
    refresh,
    outcome: currentSession.outcome,
    setPending,
    canApply,
    selectedCount: selectedItems.size,
    toggleSelection,
    clearSelection,
    resetDraft: () => {
      setCategory("");
      setAllocationsActive(false);
      setAllocations({});
      setVariantId("");
      setName("");
      setTags([]);
      setTagsActive(false);
      patchSession({ error: "", outcome: undefined });
    },
    category,
    setCategory,
    allocationsActive,
    setAllocationsActive,
    allocations,
    setAllocations,
    variantId,
    setVariantId,
    name,
    setName,
    tags,
    setTags,
    tagsActive,
    setTagsActive,
    pending,
    error: currentSession.error,
    setError,
    undo: currentSession.undo,
    apply,
    deleteSelected,
    undoChanges,
  };
}
