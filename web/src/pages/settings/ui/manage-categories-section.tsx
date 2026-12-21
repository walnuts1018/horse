import { Dialog } from "@base-ui/react/dialog";
import { Menu } from "@base-ui/react/menu";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Ellipsis, Plus, X } from "lucide-react";
import { useId, useRef, useState } from "react";

import {
  categoryColorQuery,
  changeCategoryColor,
  resolveCategoryColor,
  type ChartColor,
  type Household,
} from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { CategoryColorDot, EditSurface, InlineError } from "../../../shared/ui";
import { CategoryColorEditor } from "./category-color-editor";
import { CategoryEditorSurface } from "./category-editor-surface";
import { SettingsEditorDialog } from "./settings-editor-dialog";

import "./settings-page.css";
import styles from "./settings-page.module.css";

type Editor = { id: string; kind: "name" | "color" | "delete"; trigger: HTMLButtonElement | null };
type Category = Household["categories"][number];

export function ManageCategoriesSection({
  householdId,
  categories,
  disabled,
  hidden,
  onAdd,
  onArchive,
  onRename,
  onDelete,
  onFormClean,
}: {
  householdId: string;
  categories: Household["categories"];
  disabled: boolean;
  hidden: boolean;
  onAdd: (name: string) => Promise<void>;
  onArchive: (categoryId: string, archived: boolean) => void;
  onRename: (categoryId: string, name: string) => Promise<boolean>;
  onDelete: (categoryId: string) => Promise<void>;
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
  const selectedOption = categories.find((option) => option.id === editor?.id);
  const formID = editor ? "category:" + editor.kind + ":" + editor.id : null;
  const sorted = categories.toSorted((a, b) => a.name.localeCompare(b.name, "ja"));
  const active = sorted.filter((category) => !category.archived);
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const [creating, setCreating] = useState(false);
  const addButton = useRef<HTMLButtonElement>(null);
  const closeCreate = () => {
    onFormClean("create-category");
    setCreating(false);
  };
  const term = query.trim().normalize("NFKC").toLocaleLowerCase("ja");
  const displayed = active.filter((category) =>
    category.name.normalize("NFKC").toLocaleLowerCase("ja").includes(term),
  );
  const archived = sorted.filter((category) => category.archived);
  const close = () => {
    if (formID) onFormClean(formID);
    setEditor(null);
  };
  const open = (next: Editor) => {
    updateColor.reset();
    setEditor(next);
  };
  const finalFocus = () => (editor?.trigger?.isConnected ? editor.trigger : addButton.current);

  return (
    <section className={"panel " + styles.settingsSection} hidden={hidden}>
      <div className={"panel-heading " + styles.panelHeading}>
        <h2>カテゴリ</h2>
        <button
          ref={addButton}
          type="button"
          className="button button-soft"
          aria-label="カテゴリを追加"
          disabled={disabled}
          onClick={() => setCreating(true)}
        >
          <Plus size={16} aria-hidden="true" />
          追加
        </button>
      </div>
      {!hidden && creating && (
        <CategoryCreateEditor
          finalFocus={() => addButton.current}
          disabled={disabled}
          onClose={closeCreate}
          onAdd={onAdd}
        />
      )}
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
          category={selectedOption.id}
          label={selectedOption.name}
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
      {!hidden && editor?.kind === "delete" && selectedOption && (
        <CategoryDeleteEditor
          key={selectedOption.id}
          category={selectedOption}
          finalFocus={finalFocus}
          onClose={close}
          onDeleted={() => {
            addButton.current?.focus();
            close();
          }}
          onDelete={onDelete}
        />
      )}
    </section>
  );
}

function CategorySettingsRow({
  category,
  color,
  disabled,
  onOpen,
  onArchive,
}: {
  category: Category;
  color?: ChartColor;
  disabled: boolean;
  onOpen: (editor: Editor) => void;
  onArchive: (id: string, archived: boolean) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const swatch = useRef<HTMLButtonElement>(null);
  const edit = (kind: Editor["kind"]) =>
    onOpen({ id: category.id, kind, trigger: trigger.current });
  return (
    <li className={styles.categoryRow}>
      <div className={styles.categoryIdentity}>
        <button
          ref={swatch}
          type="button"
          className={styles.categorySwatch}
          aria-label={category.name + "の色を変更"}
          aria-haspopup="dialog"
          disabled={disabled}
          onClick={() => onOpen({ id: category.id, kind: "color", trigger: swatch.current })}
        >
          <CategoryColorDot color={resolveCategoryColor(category.id, color)} />
        </button>
        <strong>{category.name}</strong>
      </div>
      <Menu.Root>
        <Menu.Trigger
          ref={trigger}
          type="button"
          className="button icon-button"
          aria-label={category.name + "の操作"}
          disabled={disabled}
        >
          <Ellipsis size={18} aria-hidden="true" />
        </Menu.Trigger>
        <Menu.Portal>
          <Menu.Positioner className="floating-positioner" align="end" sideOffset={6}>
            <Menu.Popup className={"household-menu " + styles.householdMenu}>
              <Menu.Item onClick={() => edit("name")}>カテゴリ名を編集</Menu.Item>
              <Menu.Separator className="household-menu-divider" />
              <Menu.Item onClick={() => onArchive(category.id, !category.archived)}>
                {category.archived ? "カテゴリを再表示" : "カテゴリを非表示にする"}
              </Menu.Item>
              <Menu.Item onClick={() => edit("delete")}>カテゴリを削除</Menu.Item>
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
      description={category.name}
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

function CategoryCreateEditor({
  finalFocus,
  disabled,
  onClose,
  onAdd,
}: {
  finalFocus: () => HTMLElement | null;
  disabled: boolean;
  onClose: () => void;
  onAdd: (name: string) => Promise<void>;
}) {
  const nameInput = useRef<HTMLInputElement>(null);
  const hintId = useId();
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const name = draft.trim();
  const invalid = Array.from(name).length > 120;
  const blocked = saving || disabled;

  return (
    <CategoryEditorSurface
      title="カテゴリを追加"
      initialFocus={nameInput}
      finalFocus={finalFocus}
      onDismiss={onClose}
      pending={blocked}
    >
      <form
        className={styles.settingsEditor}
        data-unsaved-id="create-category"
        onSubmit={async (event) => {
          event.preventDefault();
          if (blocked || !name || invalid) return;
          setSaving(true);
          setError("");
          try {
            await onAdd(name);
            onClose();
          } catch (reason) {
            setError(errorMessage(reason));
            nameInput.current?.focus();
          } finally {
            setSaving(false);
          }
        }}
      >
        <label>
          カテゴリ名
          <input
            ref={nameInput}
            value={draft}
            onChange={(event) => {
              setDraft(event.currentTarget.value);
              setError("");
            }}
            aria-invalid={invalid}
            aria-describedby={invalid ? hintId : undefined}
            required
            readOnly={blocked}
          />
        </label>
        {invalid && (
          <small className={styles.categoryHint} id={hintId}>
            カテゴリ名は120文字以内で入力してください。
          </small>
        )}
        {error && <InlineError message={error} />}
        <div className={styles.settingsEditorActions}>
          <EditSurface.Close type="button" className="button button-soft" disabled={blocked}>
            キャンセル
          </EditSurface.Close>
          <button
            type="submit"
            className="button button-primary"
            disabled={blocked || !name || invalid}
          >
            {saving ? "追加中…" : "追加"}
          </button>
        </div>
      </form>
    </CategoryEditorSurface>
  );
}

function CategoryDeleteEditor({
  category,
  finalFocus,
  onClose,
  onDeleted,
  onDelete,
}: {
  category: Category;
  finalFocus: () => HTMLElement | null;
  onClose: () => void;
  onDeleted: () => void;
  onDelete: (categoryId: string) => Promise<void>;
}) {
  const cancelButton = useRef<HTMLButtonElement>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  return (
    <CategoryEditorSurface
      title="カテゴリを削除"
      description={category.name}
      initialFocus={cancelButton}
      finalFocus={finalFocus}
      onDismiss={onClose}
      pending={saving}
    >
      <div className={styles.settingsEditor}>
        {error && <InlineError message={error} />}
        <div className={styles.settingsEditorActions}>
          <EditSurface.Close
            ref={cancelButton}
            type="button"
            className="button button-soft"
            disabled={saving}
          >
            キャンセル
          </EditSurface.Close>
          <button
            type="button"
            className="button button-danger"
            disabled={saving}
            onClick={async () => {
              if (saving) return;
              setSaving(true);
              setError("");
              try {
                await onDelete(category.id);
                onDeleted();
              } catch (reason) {
                setError(errorMessage(reason));
              } finally {
                setSaving(false);
              }
            }}
          >
            {saving ? "削除中…" : "削除"}
          </button>
        </div>
      </div>
    </CategoryEditorSurface>
  );
}
