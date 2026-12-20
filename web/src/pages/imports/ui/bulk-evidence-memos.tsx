import { Dialog } from "@base-ui/react/dialog";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Files } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import {
  readEditableEvidenceMemos,
  writeEvidenceMemoBatch,
  type EditableEvidenceMemo,
} from "../api/evidence-memo-batch";

import styles from "./bulk-evidence-memos.module.css";

export function BulkEvidenceMemos({
  householdId,
  disabled,
  onSaved,
}: {
  householdId: string;
  disabled: boolean;
  onSaved: (count: number) => void;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<Map<string, EditableEvidenceMemo>>(new Map());
  const [draft, setDraft] = useState<Map<string, string>>(new Map());
  const [editing, setEditing] = useState(false);
  const [pending, setPending] = useState(false);
  const [conflict, setConflict] = useState(false);
  const [error, setError] = useState("");
  const [replaceFrom, setReplaceFrom] = useState("");
  const [replaceTo, setReplaceTo] = useState("");
  const [replacementNotice, setReplacementNotice] = useState("");
  const busy = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);
  const result = useInfiniteQuery({
    queryKey: ["editable-evidence-memos", householdId, search],
    enabled: open && !editing,
    gcTime: 0,
    retry: false,
    queryFn: ({ pageParam, signal }) =>
      readEditableEvidenceMemos(householdId, search, pageParam, signal),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.nextCursor,
  });
  const rows = result.data?.pages.flatMap(({ memos }) => memos) ?? [];
  const maximum = result.data?.pages[0]?.maximum ?? 0;
  const changes = editing
    ? [...selected.values()].flatMap((entry) => {
        const text = draft.get(entry.documentId);
        return text !== undefined && text !== entry.memo.text
          ? [{ documentId: entry.documentId, expectedRevision: entry.memo.revision, text, entry }]
          : [];
      })
    : [];

  function applyReplacement() {
    if (!editing || !replaceFrom) return;
    const next = new Map(draft);
    let updated = 0;
    for (const [id, previous] of draft) {
      const value = previous.replaceAll(replaceFrom, () => replaceTo);
      if (previous !== value) {
        updated += 1;
        next.set(id, value);
      }
    }
    setDraft(next);
    setReplacementNotice(
      updated ? `${updated}件の下書きを変更しました` : "一致する文字列はありません",
    );
  }

  function reset() {
    setSelected(new Map());
    setDraft(new Map());
    setEditing(false);
    setReplaceFrom("");
    setReplaceTo("");
    setReplacementNotice("");
    setConflict(false);
    setError("");
  }

  async function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy.current) return;
    if (!editing) {
      if (!selected.size) return;
      setDraft(
        (current) =>
          new Map([...selected].map(([id, { memo }]) => [id, current.get(id) ?? memo.text])),
      );
      setEditing(true);
      title.current?.focus();
      return;
    }
    if (conflict || !changes.length) return;
    const invalid = changes.find(
      ({ text, entry }) => !text.trim() || Array.from(text).length > entry.memo.maxLength,
    );
    if (invalid) {
      setError(`「${invalid.entry.name}」の文字数を確認してください。`);
      return;
    }
    busy.current = true;
    setPending(true);
    setError("");
    try {
      const outcome = await writeEvidenceMemoBatch(
        householdId,
        changes.map(({ entry: _entry, ...update }) => update),
      );
      if (outcome.kind === "conflict") {
        setConflict(true);
        return;
      }
      setOpen(false);
      onSaved(outcome.count);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
      busy.current = false;
    }
  }

  function submitSearch(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    const value = fields.get("search");
    setSearch(typeof value === "string" ? value.trim() : "");
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending || editing}
      onOpenChange={(next) => {
        if (busy.current) return;
        setOpen(next);
        if (next) {
          setSearch("");
          reset();
        }
      }}
    >
      <Dialog.Trigger className="button button-soft" type="button" disabled={disabled}>
        <Files size={16} aria-hidden="true" /> メモを一括編集
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              添付のメモを一括編集
            </Dialog.Title>
          </div>
          {!editing && open && (
            <form className={styles.search} onSubmit={submitSearch}>
              <label>
                添付名
                <input name="search" type="search" maxLength={240} />
              </label>
              <button className="button button-soft" type="submit">
                検索
              </button>
            </form>
          )}
          {open && (
            <form className={styles.form} onSubmit={submit}>
              {editing ? (
                <>
                  <details>
                    <summary>文字列をまとめて置換</summary>
                    <div className={styles.search}>
                      <label>
                        検索する文字列
                        <input
                          value={replaceFrom}
                          onChange={(event) => setReplaceFrom(event.target.value)}
                        />
                      </label>
                      <label>
                        置き換える文字列
                        <input
                          value={replaceTo}
                          onChange={(event) => setReplaceTo(event.target.value)}
                        />
                      </label>
                      <button
                        className="button button-soft"
                        type="button"
                        disabled={pending || conflict || !replaceFrom}
                        onClick={applyReplacement}
                      >
                        下書きに反映
                      </button>
                    </div>
                    {replacementNotice && <output>{replacementNotice}</output>}
                  </details>
                  <div className={styles.rows}>
                    {[...selected.values()].map((entry) => (
                      <div key={entry.documentId} className={styles.editor}>
                        <label>
                          {entry.name}
                          <textarea
                            rows={4}
                            name={entry.documentId}
                            value={draft.get(entry.documentId) ?? ""}
                            readOnly={pending || conflict}
                            onChange={(event) => {
                              const value = event.target.value;
                              setDraft((current) => new Map(current).set(entry.documentId, value));
                            }}
                          />
                        </label>
                        {draft.get(entry.documentId) !== entry.memo.text && (
                          <details>
                            <summary>変更前のメモ</summary>
                            <p>{entry.memo.text}</p>
                          </details>
                        )}
                      </div>
                    ))}
                  </div>
                </>
              ) : (
                <>
                  {result.isPending && <output>メモを読み込み中…</output>}
                  {result.isError && (
                    <>
                      <InlineError message={errorMessage(result.error)} />
                      <button
                        className="text-button"
                        type="button"
                        onClick={() => void result.refetch()}
                      >
                        再試行
                      </button>
                    </>
                  )}
                  {!result.isPending && !result.isError && rows.length === 0 && (
                    <p>編集できるメモはありません</p>
                  )}
                  {rows.length > 0 && (
                    <fieldset className={styles.rows}>
                      <legend className="sr-only">編集するメモ</legend>
                      {rows.map((entry) => (
                        <label className={styles.choice} key={entry.documentId}>
                          <input
                            type="checkbox"
                            checked={selected.has(entry.documentId)}
                            disabled={!selected.has(entry.documentId) && selected.size >= maximum}
                            onChange={(event) => {
                              const checked = event.target.checked;
                              setSelected((current) => {
                                const next = new Map(current);
                                if (checked && next.size < maximum)
                                  next.set(entry.documentId, entry);
                                if (!checked) next.delete(entry.documentId);
                                return next;
                              });
                            }}
                          />
                          <span>
                            <b>{entry.name}</b>
                            <small>{entry.memo.text}</small>
                          </span>
                        </label>
                      ))}
                    </fieldset>
                  )}
                  {result.hasNextPage && (
                    <button
                      className="text-button"
                      type="button"
                      disabled={result.isFetchingNextPage}
                      onClick={() => void result.fetchNextPage()}
                    >
                      {result.isFetchingNextPage ? "読み込み中…" : "さらに表示"}
                    </button>
                  )}
                  {maximum > 0 && (
                    <output>
                      {selected.size} / {maximum}件を選択中
                    </output>
                  )}
                </>
              )}
              {error && <InlineError message={error} />}
              {conflict && (
                <InlineError message="メモが更新されています。どの変更も保存していません。最新のメモを選び直してください。" />
              )}
              <div className="confirm-dialog-actions">
                {editing ? (
                  <button
                    className="button button-soft"
                    type="button"
                    disabled={pending}
                    onClick={() => {
                      if (conflict) {
                        reset();
                        void result.refetch();
                      } else {
                        setEditing(false);
                        setError("");
                      }
                    }}
                  >
                    {conflict ? "選び直す" : "選択に戻る"}
                  </button>
                ) : (
                  <Dialog.Close className="button button-soft" type="button">
                    閉じる
                  </Dialog.Close>
                )}
                {!conflict && (
                  <button
                    className="button button-primary"
                    type="submit"
                    disabled={pending || (editing ? !changes.length : !selected.size)}
                  >
                    {editing
                      ? pending
                        ? "保存中…"
                        : `変更${changes.length}件を保存`
                      : selected.size
                        ? `${selected.size}件を編集`
                        : "編集するメモを選択"}
                  </button>
                )}
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
