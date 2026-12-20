import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { useState, type SubmitEvent } from "react";

import { categoryOptions, categoryParentOptions } from "../../../entities/household";
import {
  categoryColorQuery,
  categoryColors,
  changeCategoryColor,
  parseChartColor,
  type ChartColor,
  type Household,
} from "../../../shared/api";
import { CategoryParentDialog } from "./category-parent-dialog";

import "./settings-page.css";
import styles from "./settings-page.module.css";

export function ManageCategoriesSection({
  householdId,
  categories,
  categoryName,
  disabled,
  hidden,
  onCategoryNameChange,
  onAdd,
  onArchive,
  onRename,
  onCategoryParentSaved,
  onCategoryParentPending,
  onFormDirty,
  onFormClean,
}: {
  householdId: string;
  categories: Household["categories"];
  categoryName: string;
  disabled: boolean;
  hidden: boolean;
  onCategoryNameChange: (value: string) => void;
  onAdd: (event: SubmitEvent<HTMLFormElement>) => void;
  onArchive: (categoryId: string, archived: boolean) => void;
  onRename: (categoryId: string, name: string) => Promise<boolean>;
  onCategoryParentSaved: () => Promise<void>;
  onCategoryParentPending: (pending: boolean) => void;
  onFormDirty: (formID: string) => void;
  onFormClean: (formID: string) => void;
}) {
  const client = useQueryClient();
  const colors = categoryColorQuery(householdId, !hidden);
  const colorsResult = useQuery(colors);
  const updateColor = useMutation({
    mutationFn: ({ id, color }: { id: string; color: ChartColor | null }) =>
      changeCategoryColor(householdId, id, color),
    onSuccess: async (saved) => {
      await client.cancelQueries({ queryKey: colors.queryKey });
      client.setQueryData(colors.queryKey, (current) => {
        const next = { ...current };
        if (saved.chart_color === null) delete next[saved.category_id];
        else next[saved.category_id] = saved.chart_color;
        return next;
      });
    },
  });
  const [categoryNames, setCategoryNames] = useState<Record<string, string>>({});
  const [pendingCategoryId, setPendingCategoryId] = useState<string | null>(null);
  const [parentEditor, setParentEditor] = useState<{
    id: string;
    trigger: HTMLButtonElement;
  } | null>(null);
  const selectedCategory = categories.find((category) => category.id === parentEditor?.id);
  const formID = parentEditor ? `category-parent:${parentEditor.id}` : null;
  const labeledCategories = categoryOptions(categories);
  const closeParentEditor = () => {
    if (formID) onFormClean(formID);
    setParentEditor(null);
  };
  return (
    <section className={`panel ${styles.settingsSection}`} hidden={hidden}>
      <div className={`panel-heading ${styles.panelHeading}`}>
        <div>
          <h2>カテゴリ</h2>
        </div>
        <span className="count-badge">
          {categories.filter((category) => !category.archived).length}
        </span>
      </div>
      {colorsResult.isError && (
        <button type="button" className="text-button" onClick={() => void colorsResult.refetch()}>
          色を再読み込み
        </button>
      )}
      {updateColor.isError && <p role="alert">カテゴリの色を保存できませんでした。</p>}
      <div className="category-management">
        {labeledCategories.map((category) => {
          const color = colorsResult.data?.[category.id];
          const { parentContext, label: fieldLabel } = category;
          const name = (categoryNames[category.id] ?? category.name).trim();
          const unchanged = name === category.name;
          const saving = pendingCategoryId === category.id;
          const saveLabel = saving
            ? "保存中…"
            : !name
              ? "名前を入力"
              : unchanged
                ? "変更なし"
                : "保存";
          return (
            <div className="category-management-row" key={category.id}>
              <span
                className={`category-tag ${color === undefined ? "swatch-auto" : `swatch-bg-${color}`}`}
                aria-hidden="true"
              />
              <div className="category-management-name">
                <input
                  aria-label={`${fieldLabel}のカテゴリ名`}
                  value={categoryNames[category.id] ?? category.name}
                  maxLength={120}
                  disabled={disabled}
                  onChange={(event) => {
                    const value = event.target.value;
                    setCategoryNames((current) => ({ ...current, [category.id]: value }));
                    if (value === category.name) onFormClean(`category:${category.id}`);
                    else onFormDirty(`category:${category.id}`);
                  }}
                />
                {parentContext && (
                  <small className="category-parent-context">{parentContext}</small>
                )}
              </div>
              <button
                type="button"
                className="text-button"
                disabled={disabled || !name || unchanged}
                aria-label={parentContext ? `${fieldLabel}：${saveLabel}` : undefined}
                onClick={() => {
                  setPendingCategoryId(category.id);
                  void onRename(category.id, name).then((saved) => {
                    if (saved) {
                      setCategoryNames((current) => ({ ...current, [category.id]: name }));
                      onFormClean(`category:${category.id}`);
                    }
                    setPendingCategoryId(null);
                  });
                }}
              >
                {saveLabel}
              </button>
              {(categoryNames[category.id] ?? category.name) !== category.name && (
                <button
                  type="button"
                  className="text-button"
                  aria-label={parentContext ? `${fieldLabel}の名前変更を取り消す` : undefined}
                  onClick={() => {
                    setCategoryNames((current) => ({ ...current, [category.id]: category.name }));
                    onFormClean(`category:${category.id}`);
                  }}
                >
                  取消
                </button>
              )}
              <select
                aria-label={`${fieldLabel}のグラフの色`}
                disabled={disabled || !colorsResult.isSuccess || updateColor.isPending}
                value={colorsResult.data?.[category.id] ?? ""}
                onChange={(event) =>
                  updateColor.mutate({
                    id: category.id,
                    color: parseChartColor(event.currentTarget.value),
                  })
                }
              >
                <option value="">{colorsResult.isPending ? "読込中…" : "自動色"}</option>
                {categoryColors.map((colorName, index) => (
                  <option key={colorName} value={index}>
                    {colorName}
                  </option>
                ))}
              </select>
              {!category.archived && (
                <button
                  type="button"
                  className="text-button"
                  aria-label={`${fieldLabel}の上位カテゴリを変更`}
                  disabled={disabled}
                  onClick={(event) =>
                    setParentEditor({ id: category.id, trigger: event.currentTarget })
                  }
                >
                  上位を変更
                </button>
              )}
              <button
                type="button"
                className="text-button"
                disabled={disabled || pendingCategoryId === category.id}
                aria-label={
                  parentContext
                    ? `${fieldLabel}を${category.archived ? "再表示" : "非表示"}`
                    : undefined
                }
                onClick={() => onArchive(category.id, !category.archived)}
              >
                {category.archived ? "再表示" : "非表示"}
              </button>
            </div>
          );
        })}
      </div>
      <form
        className="inline-create category-create"
        data-unsaved-id="create-category"
        onSubmit={onAdd}
      >
        <input
          aria-label="カテゴリ名"
          value={categoryName}
          onChange={(event) => onCategoryNameChange(event.target.value)}
          placeholder="カテゴリ名"
          required
          disabled={disabled}
        />
        <select name="parentId" aria-label="上位カテゴリ" disabled={disabled}>
          <option value="">上位カテゴリなし</option>
          {categoryParentOptions(categories).map(({ id, label }) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
        <button type="submit" className="button button-soft" disabled={disabled}>
          <Plus size={15} />
          追加
        </button>
      </form>
      {parentEditor && selectedCategory && formID && (
        <CategoryParentDialog
          key={parentEditor.id}
          householdId={householdId}
          category={selectedCategory}
          categories={categories}
          finalFocus={() => parentEditor.trigger}
          onClose={closeParentEditor}
          onSaved={onCategoryParentSaved}
          onPendingChange={onCategoryParentPending}
          onDirtyChange={(dirty) => {
            if (dirty) onFormDirty(formID);
            else onFormClean(formID);
          }}
        />
      )}
    </section>
  );
}
