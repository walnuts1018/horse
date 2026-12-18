import { Plus } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type SubmitEvent } from "react";

import { readTags } from "../../../entities/tag";
import { type Tag } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError, LoadingState } from "../../../shared/ui";
import { archiveTag, createTag, updateTag } from "../api/tag-management";

import styles from "./settings-page.module.css";

export function ManageTags({
  householdId,
  hidden,
  onNotice,
  onFormDirty,
  onFormClean,
  onPendingChange,
}: {
  householdId: string;
  hidden: boolean;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onFormDirty: (formID: string) => void;
  onFormClean: (formID: string) => void;
  onPendingChange: (pending: boolean) => void;
}) {
  const [tags, setTags] = useState<Tag[]>([]);
  const [tagName, setTagName] = useState("");
  const [tagDrafts, setTagDrafts] = useState<Record<string, string>>({});
  const [pending, setPending] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState("");
  const refreshSequence = useRef(0);

  const refresh = useCallback(
    async (savedTagId?: string, resetDrafts = false) => {
      const requestId = ++refreshSequence.current;
      setLoadError("");
      try {
        const result = await readTags(householdId, true);
        if (refreshSequence.current !== requestId) return;
        setTags(result);
        setTagDrafts((current) =>
          Object.fromEntries(
            result.map((tag) => [
              tag.id,
              resetDrafts || tag.id === savedTagId ? tag.name : (current[tag.id] ?? tag.name),
            ]),
          ),
        );
      } catch (reason) {
        if (refreshSequence.current !== requestId) return;
        setLoadError(errorMessage(reason));
        throw reason;
      } finally {
        if (refreshSequence.current === requestId) setLoading(false);
      }
    },
    [householdId],
  );

  useEffect(() => {
    if (hidden) return;
    queueMicrotask(() => {
      void refresh(undefined, true).catch(() => undefined);
    });
  }, [hidden, refresh]);

  const saveTag = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = tagName.trim();
    if (!name) return;
    setPending(true);
    onPendingChange(true);
    try {
      await createTag({ householdId, name });
      onFormClean("create-tag");
      setTagName("");
      await refresh();
      onNotice("タグを追加しました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      setPending(false);
      onPendingChange(false);
    }
  };

  const renameTag = async (tag: Tag) => {
    const name = (tagDrafts[tag.id] ?? tag.name).trim();
    if (!name || name === tag.name) return;
    setPending(true);
    onPendingChange(true);
    try {
      await updateTag({ tagId: tag.id, baseRevision: tag.revision, name });
      onFormClean(`tag:${tag.id}`);
      await refresh(tag.id);
      onNotice("タグ名を保存しました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      setPending(false);
      onPendingChange(false);
    }
  };

  const toggleTagVisibility = async (tag: Tag) => {
    setPending(true);
    onPendingChange(true);
    try {
      await archiveTag({ tagId: tag.id, baseRevision: tag.revision, archived: !tag.archived });
      await refresh();
      onNotice(tag.archived ? "タグを再表示しました" : "タグを非表示にしました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      setPending(false);
      onPendingChange(false);
    }
  };

  return (
    <section className={`panel ${styles.settingsSection}`} hidden={hidden}>
      <div className={`panel-heading ${styles.panelHeading}`}>
        <div>
          <h2>タグ</h2>
        </div>
        <span className="count-badge">{tags.filter((tag) => !tag.archived).length}</span>
      </div>
      {loading && !tags.length && <LoadingState label="タグを読み込んでいます" compact />}
      {loadError && (
        <div className="settlement-load-error">
          <InlineError message={loadError} />
          <button
            className="text-button"
            type="button"
            disabled={loading}
            onClick={() => {
              setLoading(true);
              void refresh().catch(() => undefined);
            }}
          >
            再試行
          </button>
        </div>
      )}
      <div className={styles.settingsRows}>
        {tags.map((tag) => (
          <div className={styles.settingRow} key={tag.id}>
            <input
              aria-label={`${tag.name}のタグ名`}
              value={tagDrafts[tag.id] ?? tag.name}
              disabled={tag.archived}
              onChange={(event) => {
                setTagDrafts((current) => ({ ...current, [tag.id]: event.target.value }));
                if (event.target.value === tag.name) onFormClean(`tag:${tag.id}`);
                else onFormDirty(`tag:${tag.id}`);
              }}
            />
            <button
              type="button"
              className="text-button"
              disabled={
                pending || tag.archived || (tagDrafts[tag.id] ?? tag.name).trim() === tag.name
              }
              onClick={() => void renameTag(tag)}
            >
              保存
            </button>
            {(tagDrafts[tag.id] ?? tag.name) !== tag.name && (
              <button
                type="button"
                className="text-button"
                onClick={() => {
                  setTagDrafts((current) => ({ ...current, [tag.id]: tag.name }));
                  onFormClean(`tag:${tag.id}`);
                }}
              >
                取消
              </button>
            )}
            <button
              type="button"
              className="text-button"
              disabled={pending}
              onClick={() => void toggleTagVisibility(tag)}
            >
              {tag.archived ? "再表示" : "非表示"}
            </button>
          </div>
        ))}
      </div>
      <form
        className="inline-create"
        data-unsaved-id="create-tag"
        onSubmit={(event) => void saveTag(event)}
      >
        <input
          aria-label="タグ名"
          value={tagName}
          onChange={(event) => setTagName(event.target.value)}
          placeholder="タグ名"
          maxLength={80}
          required
        />
        <button type="submit" className="button button-soft" disabled={pending}>
          <Plus size={15} />
          追加
        </button>
      </form>
    </section>
  );
}
