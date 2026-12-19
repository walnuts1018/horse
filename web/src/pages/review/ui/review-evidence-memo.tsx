import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import { ApiError, type PurchaseEvidenceMemo } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { updateEvidenceMemo } from "../api/update-evidence-memo";

import styles from "./review-evidence-memo.module.css";

type Draft = { text: string; revision: number; originalText: string };
type Conflict = { latest?: PurchaseEvidenceMemo | null };

export function ReviewEvidenceMemo({
  documentId,
  label,
  memo,
  children,
  editing,
  disabled,
  onEditingChange,
  onSaved,
  readLatest,
}: {
  documentId: string;
  label: string;
  memo: PurchaseEvidenceMemo;
  children: ReactNode;
  editing: boolean;
  disabled: boolean;
  onEditingChange: (active: boolean) => void;
  onSaved: (memo: PurchaseEvidenceMemo) => Promise<void>;
  readLatest: () => Promise<PurchaseEvidenceMemo | null>;
}) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [conflict, setConflict] = useState<Conflict>();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [pending, setPending] = useState(false);
  const busy = useRef(false);
  const fieldId = useId();
  const limitId = useId();
  const textarea = useRef<HTMLTextAreaElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);

  useEffect(() => {
    if (editing) textarea.current?.focus();
    else if (restoreFocus.current) {
      restoreFocus.current = false;
      trigger.current?.focus();
    }
  }, [editing]);

  const begin = async () => {
    if (disabled || !memo.editable || busy.current) return;
    busy.current = true;
    setPending(true);
    setError("");
    setNotice("");
    setConflict(undefined);
    try {
      const latest = await readLatest();
      if (!latest?.editable) {
        setError("この根拠メモは編集できなくなりました");
        return;
      }
      setDraft({ text: latest.text, revision: latest.revision, originalText: latest.text });
      onEditingChange(true);
    } catch {
      setError("最新の根拠メモを取得できませんでした");
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const close = (saved = false) => {
    restoreFocus.current = true;
    setDraft(null);
    setConflict(undefined);
    setError("");
    setNotice(saved ? "メモを保存しました" : "");
    onEditingChange(false);
  };

  const reload = async () => {
    setError("");
    try {
      setConflict({ latest: await readLatest() });
    } catch {
      setConflict({});
      setError("最新の根拠メモを取得できませんでした");
    }
  };

  const retryRead = async () => {
    if (busy.current) return;
    busy.current = true;
    setPending(true);
    try {
      await reload();
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const base = conflict ? conflict.latest : draft;
  const editable = conflict ? conflict.latest?.editable === true : memo.editable;
  const maximum = conflict?.latest?.maxLength ?? memo.maxLength;
  const characters = Array.from(draft?.text ?? "");
  const invalidText =
    characters.length > maximum
      ? `${maximum.toLocaleString("ja-JP")}文字以内で入力`
      : characters.some(
            (character) => /\p{Cc}/u.test(character) && !["\n", "\r", "\t"].includes(character),
          )
        ? "使用できない文字が含まれています"
        : "";
  const canSave =
    draft &&
    base &&
    editable &&
    !invalidText &&
    draft.text.trim() !== "" &&
    (conflict !== undefined || draft.text !== draft.originalText);
  const save = async () => {
    if (!canSave || busy.current) return;
    busy.current = true;
    setPending(true);
    setError("");
    try {
      await onSaved(
        await updateEvidenceMemo(documentId, { text: draft.text, expectedRevision: base.revision }),
      );
      close(true);
    } catch (reason) {
      if (reason instanceof ApiError && reason.status === 409) {
        await reload();
      } else if (reason instanceof ApiError && reason.status === 404) {
        setConflict({ latest: null });
      } else {
        setError(errorMessage(reason));
      }
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  if (!editing || !draft) {
    return (
      <div className={styles.memo}>
        {children}
        {memo.editable && (
          <button
            ref={trigger}
            type="button"
            className="button button-soft"
            disabled={disabled || pending}
            onClick={() => void begin()}
          >
            メモを編集
          </button>
        )}
        {notice && <output>{notice}</output>}
        {error && <p role="alert">{error}</p>}
      </div>
    );
  }

  return (
    <form
      className={styles.memo}
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <label htmlFor={fieldId}>{label === "メモ" ? "根拠メモ" : label}</label>
      <textarea
        id={fieldId}
        ref={textarea}
        rows={4}
        value={draft.text}
        readOnly={pending}
        aria-invalid={Boolean(invalidText)}
        aria-describedby={invalidText ? limitId : undefined}
        onChange={(event) => setDraft({ ...draft, text: event.currentTarget.value })}
      />
      {invalidText && <p id={limitId}>{invalidText}</p>}
      {conflict?.latest && (
        <output className={styles.conflict}>
          <strong>最新の根拠メモ</strong>
          <span>{conflict.latest.text}</span>
        </output>
      )}
      {conflict?.latest === null || conflict?.latest?.editable === false ? (
        <p role="alert">この根拠メモは編集できなくなりました</p>
      ) : null}
      {error && <p role="alert">{error}</p>}
      <div className={styles.actions}>
        {conflict && conflict.latest === undefined && (
          <button
            className="button button-soft"
            type="button"
            disabled={pending}
            onClick={() => void retryRead()}
          >
            最新のメモを再取得
          </button>
        )}
        <button
          className="button button-soft"
          type="button"
          disabled={pending}
          onClick={() => close()}
        >
          キャンセル
        </button>
        <button className="button button-primary" type="submit" disabled={pending || !canSave}>
          {pending ? "保存中…" : conflict ? "入力した内容で保存" : "メモを保存"}
        </button>
      </div>
    </form>
  );
}
