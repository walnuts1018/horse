import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";

import type { Household } from "../../../shared/api";

import { categoryParentOptions } from "../../../entities/household";
import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui";
import { readCategoryParent, updateCategoryParent } from "../api/category-management";

type Category = Household["categories"][number];

export function CategoryParentDialog({
  householdId,
  category,
  categories,
  finalFocus,
  onClose,
  onSaved,
  onPendingChange,
  onDirtyChange,
}: {
  householdId: string;
  category: Category;
  categories: readonly Category[];
  finalFocus: () => HTMLElement | null;
  onClose: () => void;
  onSaved: () => Promise<void>;
  onPendingChange: (pending: boolean) => void;
  onDirtyChange: (dirty: boolean) => void;
}) {
  const current = useQuery({
    queryKey: ["category-parent", householdId, category.id],
    queryFn: () => readCategoryParent(householdId, category.id),
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const [draft, setDraft] = useState<{ parent: string; revision: number } | null>(null);
  const edit = useMutation({ mutationFn: updateCategoryParent });
  const options = categoryParentOptions(categories, category.id);
  const initial = (current.data ? current.data.parentId : category.parentId) ?? "";
  const chosen = draft?.parent ?? initial;
  const valid = chosen === "" || options.some(({ id }) => id === chosen);
  const changedOnServer = draft !== null && draft.revision !== current.data?.revision;
  const canSave =
    current.isSuccess &&
    !current.isFetching &&
    !edit.isPending &&
    !category.archived &&
    !changedOnServer &&
    valid &&
    initial !== chosen;

  const reload = () => {
    setDraft(null);
    onDirtyChange(false);
    edit.reset();
    void current.refetch();
  };

  const save = async () => {
    if (!canSave) return;
    onPendingChange(true);
    try {
      const saved = await edit
        .mutateAsync({
          householdId,
          categoryId: category.id,
          parentId: chosen || null,
          expectedRevision: current.data.revision,
        })
        .then(
          () => true,
          () => false,
        );
      if (saved) {
        onClose();
        await onSaved();
      }
    } finally {
      onPendingChange(false);
    }
  };

  return (
    <ConfirmDialog
      open
      onOpenChange={(open) => {
        if (!open && !edit.isPending) onClose();
      }}
      title="上位カテゴリを変更"
      description={category.name}
      confirmLabel={edit.isPending ? "保存中…" : current.isPending ? "読込中…" : "保存"}
      confirmDisabled={!canSave}
      cancelDisabled={edit.isPending}
      onConfirm={() => void save()}
      finalFocus={finalFocus}
    >
      <label className="category-parent-field">
        上位カテゴリ
        <select
          value={chosen}
          disabled={!current.isSuccess || edit.isPending || current.isFetching}
          onChange={(event) => {
            if (!current.data) return;
            const parent = event.currentTarget.value;
            setDraft(parent === initial ? null : { parent, revision: current.data.revision });
            onDirtyChange(parent !== initial);
          }}
        >
          <option value="">上位カテゴリなし</option>
          {!valid && (
            <option value={chosen} disabled>
              選べない上位カテゴリ
            </option>
          )}
          {options.map(({ id, label }) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {(current.isError || edit.isError || changedOnServer || category.archived) && (
        <p role="alert">
          {category.archived
            ? "非表示のカテゴリは移動できません"
            : changedOnServer
              ? "カテゴリが変更されました"
              : errorMessage(current.error ?? edit.error)}
          {!category.archived && (
            <button type="button" className="text-button" onClick={reload}>
              読み込み直す
            </button>
          )}
        </p>
      )}
    </ConfirmDialog>
  );
}
