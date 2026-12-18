import { useCallback, useId, useRef, useState, type SubmitEvent } from "react";

import { errorMessage } from "../../../shared/lib";

import styles from "./edit-account-name.module.css";

type FocusTarget = "input" | "trigger";

export function EditAccountName({
  account,
  pending,
  rename,
  clean,
}: {
  account: { id: string; name: string };
  pending: boolean;
  rename: (accountId: string, expectedName: string, name: string) => Promise<void>;
  clean: (accountId: string) => void;
}) {
  const [draft, setDraft] = useState<{ initial: string; name: string } | null>(null);
  const [error, setError] = useState("");
  const errorId = useId();
  const nextFocus = useRef<FocusTarget | null>(null);
  const input = useRef<HTMLInputElement | null>(null);
  const setInput = useCallback((node: HTMLInputElement | null) => {
    input.current = node;
    if (node && nextFocus.current === "input") {
      nextFocus.current = null;
      node.focus();
    }
  }, []);
  const setTrigger = useCallback((node: HTMLButtonElement | null) => {
    if (node && nextFocus.current === "trigger") {
      nextFocus.current = null;
      node.focus();
    }
  }, []);

  const close = () => {
    nextFocus.current = "trigger";
    setDraft(null);
  };

  if (!draft) {
    return (
      <button
        ref={setTrigger}
        type="button"
        className={`text-button ${styles.trigger}`}
        aria-label={`${account.name}の名前を変更`}
        aria-disabled={pending}
        onClick={() => {
          if (pending) return;
          nextFocus.current = "input";
          setError("");
          setDraft({ initial: account.name, name: account.name });
        }}
      >
        名前を変更
      </button>
    );
  }

  const name = draft.name.trim();
  const valid = name !== "" && new TextEncoder().encode(name).length <= 120;
  const conflict = draft.initial !== account.name;
  const fieldError = conflict
    ? "名前が変更されています。取消を押してから開き直してください。"
    : !valid
      ? name
        ? "口座・カード名を短くしてください。"
        : "口座・カード名を入力してください。"
      : error;
  const canSave = !pending && valid && !conflict && name !== draft.initial;

  const submit = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!canSave) return;
    setError("");
    try {
      await rename(account.id, draft.initial, name);
      close();
    } catch (reason) {
      setError(errorMessage(reason));
      input.current?.focus();
    }
  };

  return (
    <form
      className={styles.form}
      data-unsaved-id={`account-name:${account.id}`}
      onSubmit={(event) => void submit(event)}
    >
      <label className={styles.field}>
        口座・カード名
        <input
          ref={setInput}
          required
          maxLength={120}
          value={draft.name}
          readOnly={pending}
          aria-invalid={Boolean(fieldError)}
          aria-describedby={fieldError ? errorId : undefined}
          onChange={(event) => {
            setError("");
            setDraft({ ...draft, name: event.target.value });
          }}
        />
      </label>
      {fieldError && (
        <small id={errorId} className={styles.error} role={conflict || error ? "alert" : undefined}>
          {fieldError}
        </small>
      )}
      <div className={styles.actions}>
        <button type="submit" className="button button-soft" disabled={!canSave}>
          保存
        </button>
        <button
          type="button"
          className="text-button"
          disabled={pending}
          onClick={() => {
            clean(account.id);
            close();
          }}
        >
          取消
        </button>
      </div>
    </form>
  );
}
