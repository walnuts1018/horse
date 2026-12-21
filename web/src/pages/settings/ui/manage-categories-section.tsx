import { Dialog } from "@base-ui/react/dialog";
import { Menu } from "@base-ui/react/menu";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Ellipsis, Plus, X } from "lucide-react";
import { useId, useRef, useState, type SubmitEvent } from "react";

import { categoryOptions, categoryParentOptions } from "../../../entities/household";
import {
  categoryColorQuery,
  categoryColors,
  changeCategoryColor,
  parseChartColor,
  type ChartColor,
  type Household,
} from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { CategoryParentDialog } from "./category-parent-dialog";
import { SettingsEditorDialog } from "./settings-editor-dialog";

import "./settings-page.css";
import styles from "./settings-page.module.css";

type Editor = { id: string; kind: "name" | "color" | "parent"; trigger: HTMLButtonElement | null };
type Category = ReturnType<typeof categoryOptions>[number];

export function ManageCategoriesSection({
  householdId,
  categories,
  disabled,
  hidden,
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
  disabled: boolean;
  hidden: boolean;
  onAdd: (name: string, parentId: string | null) => Promise<void>;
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
  const [editor, setEditor] = useState<Editor | null>(null);
  const options = categoryOptions(categories);
  const selectedOption = options.find((option) => option.id === editor?.id);
  const formID = editor ? "category:" + editor.kind + ":" + editor.id : null;
  const parents = categoryParentOptions(categories);
  const activePaths = new Map(parents.map(({ id, label }) => [id, label] as const));
  const active = options
    .filter((category) => !category.archived)
    .toSorted((a, b) =>
      (activePaths.get(a.id) ?? a.label).localeCompare(activePaths.get(b.id) ?? b.label, "ja"),
    );
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const [categoryName, setCategoryName] = useState("");
  const [parentId, setParentId] = useState("");
  const [addError, setAddError] = useState("");
  const [adding, setAdding] = useState(false);
  const addingRef = useRef(false);
  const nameInput = useRef<HTMLInputElement>(null);
  const nameHintId = useId();
  const trimmedName = categoryName.trim();
  const validName = trimmedName !== "" && Array.from(trimmedName).length <= 120;
  const hasAncestors = parents.length > 0;
  const add = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (addingRef.current || disabled || !validName) return;
    addingRef.current = true;
    setAdding(true);
    setAddError("");
    try {
      await onAdd(trimmedName, parentId || null);
      setCategoryName("");
      setParentId("");
      nameInput.current?.focus();
    } catch (error) {
      setAddError(errorMessage(error));
    } finally {
      addingRef.current = false;
      setAdding(false);
    }
  };
  const term = query.trim().normalize("NFKC").toLocaleLowerCase("ja");
  const displayed = active.filter((category) =>
    (activePaths.get(category.id) ?? category.label)
      .normalize("NFKC")
      .toLocaleLowerCase("ja")
      .includes(term),
  );
  const archived = options.filter((category) => category.archived);
  const addDisclosure = useRef<HTMLElement>(null);
  const close = () => {
    if (formID) onFormClean(formID);
    setEditor(null);
  };
  const open = (next: Editor) => {
    updateColor.reset();
    setEditor(next);
  };
  const finalFocus = () => (editor?.trigger?.isConnected ? editor.trigger : addDisclosure.current);

  return (
    <section className={"panel " + styles.settingsSection} hidden={hidden}>
      <div className={"panel-heading " + styles.panelHeading}>
        <h2>カテゴリ</h2>
      </div>
      <details
        className={styles.categoryAdd}
        onToggle={(event) => {
          if (event.currentTarget.open) nameInput.current?.focus();
        }}
      >
        <summary ref={addDisclosure}>カテゴリを追加</summary>
        <form
          className={"category-create " + styles.settingsEditor}
          data-unsaved-id="create-category"
          onSubmit={(event) => void add(event)}
        >
          <label>
            カテゴリ名
            <input
              ref={nameInput}
              value={categoryName}
              onChange={(event) => {
                setCategoryName(event.target.value);
                setAddError("");
              }}
              aria-invalid={trimmedName !== "" && !validName}
              aria-describedby={trimmedName !== "" && !validName ? nameHintId : undefined}
              placeholder="カテゴリ名"
              required
              readOnly={disabled || adding}
            />
          </label>
          {trimmedName !== "" && !validName && (
            <small className={styles.categoryHint} id={nameHintId}>
              カテゴリ名は120文字以内で入力してください。
            </small>
          )}
          {hasAncestors && (
            <label>
              上位カテゴリ
              <select
                value={parentId}
                disabled={disabled || adding}
                onChange={(event) => {
                  setParentId(event.currentTarget.value);
                  setAddError("");
                }}
              >
                <option value="">上位カテゴリなし</option>
                {parents.map(({ id, label }) => (
                  <option key={id} value={id}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
          )}
          {addError && <InlineError message={addError} />}
          <button
            type="submit"
            className="button button-primary"
            disabled={disabled || adding || !validName}
          >
            <Plus size={16} aria-hidden="true" />
            {adding ? "追加中…" : !trimmedName ? "カテゴリ名を入力" : "追加"}
          </button>
        </form>
      </details>
      {(active.length >= 10 || query !== "") && (
        <>
          <div className={styles.categorySearch}>
            <input
              ref={search}
              className={styles.settingsSearch}
              aria-label="使用中のカテゴリを検索"
              placeholder="カテゴリを検索"
              value={query}
              onChange={(event) => setQuery(event.currentTarget.value)}
            />
            {query !== "" && (
              <button
                type="button"
                className="button icon-button"
                aria-label="カテゴリの検索をクリア"
                title="検索をクリア"
                onClick={() => {
                  setQuery("");
                  search.current?.focus();
                }}
              >
                <X size={16} aria-hidden="true" />
              </button>
            )}
          </div>
          <output className={styles.categorySearchCount}>{displayed.length}件</output>
        </>
      )}
      {active.length === 0 ? (
        <p className={styles.settingsEmpty}>使用中のカテゴリはありません</p>
      ) : null}
      {displayed.length > 0 && (
        <ul className={styles.categoryList} aria-label="使用中のカテゴリ">
          {displayed.map((category) => (
            <CategorySettingsRow
              key={category.id}
              category={category}
              parentContext={
                category.parentContext ??
                (category.parentId ? (activePaths.get(category.parentId) ?? null) : null)
              }
              color={colorsResult.data?.[category.id]}
              disabled={disabled}
              onOpen={open}
              onArchive={onArchive}
            />
          ))}
        </ul>
      )}
      {archived.length > 0 && (
        <details className={styles.settingsHistory}>
          <summary>非表示のカテゴリ ({archived.length})</summary>
          <ul className={styles.categoryList} aria-label="非表示のカテゴリ">
            {archived.map((category) => (
              <CategorySettingsRow
                key={category.id}
                category={category}
                color={colorsResult.data?.[category.id]}
                disabled={disabled}
                onOpen={open}
                onArchive={onArchive}
              />
            ))}
          </ul>
        </details>
      )}
      {!hidden && editor?.kind === "parent" && selectedOption && formID && (
        <CategoryParentDialog
          key={editor.id}
          householdId={householdId}
          category={selectedOption}
          categories={categories}
          finalFocus={finalFocus}
          onClose={close}
          onSaved={onCategoryParentSaved}
          onPendingChange={onCategoryParentPending}
          onDirtyChange={(dirty) => {
            if (dirty) onFormDirty(formID);
            else onFormClean(formID);
          }}
        />
      )}
      {!hidden && editor?.kind === "name" && selectedOption && formID && (
        <CategoryNameEditor
          key={editor.id}
          category={selectedOption}
          disabled={disabled}
          finalFocus={finalFocus}
          formID={formID}
          onClose={close}
          saveName={onRename}
        />
      )}
      {!hidden && editor?.kind === "color" && selectedOption && formID && (
        <CategoryColorEditor
          key={editor.id}
          category={selectedOption}
          color={colorsResult.data?.[selectedOption.id]}
          loaded={colorsResult.isSuccess}
          loading={colorsResult.isPending}
          saving={updateColor.isPending}
          failed={updateColor.isError}
          formID={formID}
          finalFocus={finalFocus}
          onClose={close}
          retry={() => void colorsResult.refetch()}
          onSave={(color) =>
            updateColor.mutate({ id: selectedOption.id, color }, { onSuccess: close })
          }
        />
      )}
    </section>
  );
}

function CategorySettingsRow({
  category,
  parentContext = category.parentContext,
  color,
  disabled,
  onOpen,
  onArchive,
}: {
  category: Category;
  parentContext?: string | null;
  color?: ChartColor;
  disabled: boolean;
  onOpen: (editor: Editor) => void;
  onArchive: (id: string, archived: boolean) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const edit = (kind: Editor["kind"]) =>
    onOpen({ id: category.id, kind, trigger: trigger.current });
  return (
    <li className={styles.categoryRow}>
      <div className={styles.categoryIdentity}>
        <span
          className={`category-tag ${color === undefined ? "swatch-auto" : "swatch-bg-" + color}`}
          aria-hidden="true"
        />
        <div>
          <strong>{category.name}</strong>
          {parentContext && <small>{parentContext}</small>}
        </div>
      </div>
      <Menu.Root>
        <Menu.Trigger
          ref={trigger}
          type="button"
          className="button icon-button"
          aria-label={category.label + "の操作"}
          disabled={disabled}
        >
          <Ellipsis size={18} aria-hidden="true" />
        </Menu.Trigger>
        <Menu.Portal>
          <Menu.Positioner className="floating-positioner" align="end" sideOffset={6}>
            <Menu.Popup className={"household-menu " + styles.householdMenu}>
              <Menu.Item onClick={() => edit("name")}>カテゴリ名を編集</Menu.Item>
              <Menu.Item onClick={() => edit("color")}>グラフの色を変更</Menu.Item>
              {!category.archived && (
                <Menu.Item onClick={() => edit("parent")}>上位カテゴリを変更</Menu.Item>
              )}
              <Menu.Separator className="household-menu-divider" />
              <Menu.Item onClick={() => onArchive(category.id, !category.archived)}>
                {category.archived ? "カテゴリを再表示" : "カテゴリを非表示にする"}
              </Menu.Item>
            </Menu.Popup>
          </Menu.Positioner>
        </Menu.Portal>
      </Menu.Root>
    </li>
  );
}

function CategoryNameEditor({
  category,
  disabled,
  finalFocus,
  formID,
  onClose,
  saveName,
}: {
  category: Category;
  disabled: boolean;
  finalFocus: () => HTMLElement | null;
  formID: string;
  onClose: () => void;
  saveName: (id: string, name: string) => Promise<boolean>;
}) {
  const nameInput = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState(category.name);
  const [failed, setFailed] = useState(false);
  const unchanged = draft.trim() === category.name;
  return (
    <SettingsEditorDialog
      title="カテゴリ名を編集"
      description={category.label}
      initialFocus={nameInput}
      finalFocus={finalFocus}
      onDismiss={onClose}
      pending={disabled}
    >
      <form
        className={styles.settingsEditor}
        data-unsaved-id={formID}
        onSubmit={(event) => {
          event.preventDefault();
          if (disabled || unchanged || !draft.trim()) return;
          setFailed(false);
          void saveName(category.id, draft.trim()).then((saved) => {
            if (saved) onClose();
            else setFailed(true);
          });
        }}
      >
        <label>
          カテゴリ名
          <input
            ref={nameInput}
            maxLength={120}
            required
            readOnly={disabled}
            value={draft}
            onChange={(event) => setDraft(event.currentTarget.value)}
          />
        </label>
        {failed && <InlineError message="カテゴリ名を保存できませんでした。" />}
        <div className={styles.settingsEditorActions}>
          <Dialog.Close type="button" className="button button-soft" disabled={disabled}>
            キャンセル
          </Dialog.Close>
          <button
            type="submit"
            className="button button-primary"
            disabled={disabled || unchanged || !draft.trim()}
          >
            {disabled ? "保存中…" : unchanged ? "変更なし" : "保存"}
          </button>
        </div>
      </form>
    </SettingsEditorDialog>
  );
}

function CategoryColorEditor({
  category,
  color,
  loaded,
  loading,
  saving,
  failed,
  onSave,
  retry,
  finalFocus,
  formID,
  onClose,
}: {
  category: Category;
  color?: ChartColor;
  loaded: boolean;
  loading: boolean;
  saving: boolean;
  failed: boolean;
  onSave: (color: ChartColor | null) => void;
  retry: () => void;
  finalFocus: () => HTMLElement | null;
  formID: string;
  onClose: () => void;
}) {
  const initial = color === undefined ? "" : String(color);
  const input = useRef<HTMLSelectElement>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const next = draft ?? initial;
  const nextColor = parseChartColor(next);
  return (
    <SettingsEditorDialog
      title="グラフの色を変更"
      description={category.label}
      initialFocus={input}
      finalFocus={finalFocus}
      onDismiss={onClose}
      pending={saving}
    >
      <form
        className={styles.settingsEditor}
        data-unsaved-id={formID}
        onSubmit={(event) => {
          event.preventDefault();
          if (!loaded || saving || next === initial) return;
          onSave(parseChartColor(next));
        }}
      >
        <label>
          グラフの色
          <span className={styles.categoryColorSelect}>
            {loaded && (
              <span
                aria-hidden="true"
                className={`category-tag ${nextColor === null ? "swatch-auto" : "swatch-bg-" + nextColor}`}
              />
            )}
            <select
              ref={input}
              value={next}
              disabled={!loaded || saving}
              onChange={(event) => setDraft(event.currentTarget.value)}
            >
              <option value="">{loading ? "読み込み中…" : "自動"}</option>
              {categoryColors.map((name, index) => (
                <option key={name} value={index}>
                  {name}
                </option>
              ))}
            </select>
          </span>
        </label>
        {failed && <InlineError message="グラフの色を保存できませんでした。" />}
        {!loaded && !loading && (
          <button type="button" className="button button-soft" onClick={retry}>
            色を再読み込み
          </button>
        )}
        <div className={styles.settingsEditorActions}>
          <Dialog.Close type="button" className="button button-soft" disabled={saving}>
            キャンセル
          </Dialog.Close>
          <button
            type="submit"
            className="button button-primary"
            disabled={!loaded || saving || next === initial}
          >
            {saving ? "保存中…" : next === initial && loaded ? "変更なし" : "保存"}
          </button>
        </div>
      </form>
    </SettingsEditorDialog>
  );
}
