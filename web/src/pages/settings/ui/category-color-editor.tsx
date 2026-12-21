import { useState } from "react";

import { categoryColorPalette, resolveCategoryColor, type ChartColor } from "../../../shared/api";
import { CategoryColorDot, EditSurface, InlineError } from "../../../shared/ui";
import { CategoryEditorSurface } from "./category-editor-surface";

import styles from "./settings-page.module.css";

export function CategoryColorEditor({
  category,
  label,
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
  category: string;
  label: string;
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
  const initial = color ?? null;
  const [draft, setDraft] = useState<ChartColor | null | undefined>();
  const next = draft === undefined ? initial : draft;
  const selected = categoryColorPalette.find(({ value }) => value === next);

  return (
    <CategoryEditorSurface
      title="カテゴリの色"
      description={label}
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
          onSave(next);
        }}
      >
        {loaded ? (
          <fieldset className={styles.colorPicker} disabled={saving}>
            <legend>色</legend>
            <label className={styles.autoColor}>
              <input
                type="radio"
                name="category-color"
                checked={next === null}
                onChange={() => setDraft(null)}
              />
              <CategoryColorDot color={resolveCategoryColor(category)} />
              自動
            </label>
            <div className={styles.colorChoices}>
              {categoryColorPalette.map(({ value, name, hex }) => (
                <label className={styles.colorChoice} key={value} title={name}>
                  <input
                    type="radio"
                    name="category-color"
                    aria-label={name}
                    checked={value === next}
                    onChange={() => setDraft(value)}
                  />
                  <span className={styles.colorChoicePreview} aria-hidden="true">
                    <CategoryColorDot color={hex} />
                  </span>
                </label>
              ))}
            </div>
            <output className={styles.colorSelection}>{selected?.name ?? "自動"}</output>
          </fieldset>
        ) : loading ? (
          <output>色を読み込み中…</output>
        ) : (
          <button type="button" className="button button-soft" onClick={retry}>
            色を再読み込み
          </button>
        )}
        {failed && <InlineError message="色を保存できませんでした。" />}
        <div className={styles.settingsEditorActions}>
          <EditSurface.Close type="button" className="button button-soft" disabled={saving}>
            キャンセル
          </EditSurface.Close>
          <button
            type="submit"
            className="button button-primary"
            disabled={!loaded || saving || next === initial}
          >
            {saving ? "保存中…" : next === initial && loaded ? "変更なし" : "保存"}
          </button>
        </div>
      </form>
    </CategoryEditorSurface>
  );
}
