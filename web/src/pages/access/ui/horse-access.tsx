import { ChevronRight, Plus } from "lucide-react";
import { useId, useRef, useState, type SubmitEvent } from "react";

import { isValidHouseholdName } from "../../../entities/household";
import { errorMessage } from "../../../shared/lib";

import styles from "./horse-access.module.css";

export function HorseSignIn({
  loginHref,
  pendingInvitation = "",
  error = "",
}: {
  loginHref: string;
  pendingInvitation?: string;
  error?: string;
}) {
  return (
    <main className="auth-screen">
      <div className="auth-card">
        <div className="brand-mark" aria-hidden="true">
          h
        </div>
        <h1>Horse</h1>
        <a className="button button-primary button-wide" href={loginHref}>
          {pendingInvitation ? "ログインして招待を確認" : "ログイン"}
          <ChevronRight size={18} aria-hidden="true" />
        </a>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </main>
  );
}

export function HouseholdSelection({
  households,
  unavailable = false,
  onSelect,
  onCreated,
  onCreate,
}: {
  households: Array<{ id: string; name: string }>;
  unavailable?: boolean;
  onSelect: (id: string) => void;
  onCreated: (created: { id: string; name: string }) => void;
  onCreate: (name: string) => Promise<{ id: string; name: string }>;
}) {
  const [name, setName] = useState("");
  const [nameError, setNameError] = useState("");
  const [creationError, setCreationError] = useState("");
  const [pending, setPending] = useState(false);
  const nameId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const otherHouseholds = useId();
  const inFlight = useRef(false);
  const create = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (inFlight.current) return;
    const value = name.trim();
    if (!isValidHouseholdName(value)) {
      setNameError(value ? "家計簿名を短くしてください。" : "家計簿名を入力してください。");
      inputRef.current?.focus();
      return;
    }
    inFlight.current = true;
    setCreationError("");
    setPending(true);
    try {
      const household = await onCreate(value);
      onCreated(household);
    } catch (reason) {
      setCreationError(errorMessage(reason));
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  };
  const hasHouseholds = households.length > 0;
  const creationForm = (
    <form className={styles.creation} aria-busy={pending} onSubmit={create} noValidate>
      <div className={styles.formRow}>
        <label htmlFor={nameId}>家計簿名</label>
        <input
          ref={inputRef}
          id={nameId}
          name="householdName"
          autoComplete="off"
          value={name}
          onChange={(event) => {
            setName(event.currentTarget.value);
            setNameError("");
            setCreationError("");
          }}
          aria-invalid={!!nameError}
          aria-describedby={
            nameError ? `${nameId}-error` : creationError ? `${nameId}-failure` : undefined
          }
          readOnly={pending}
          required
        />
        <button className="button button-primary" type="submit" aria-disabled={pending}>
          {pending ? "家計簿を作成中…" : "家計簿を作成"} <Plus size={16} aria-hidden="true" />
        </button>
      </div>
      <div aria-live="polite">
        {nameError && (
          <p id={`${nameId}-error`} className="inline-error">
            {nameError}
          </p>
        )}
        {creationError && (
          <p id={`${nameId}-failure`} className="inline-error">
            {creationError}
          </p>
        )}
      </div>
    </form>
  );
  return (
    <section className="welcome-panel">
      <h1 className={styles.heading}>
        {unavailable
          ? "家計簿を開けません"
          : households.length > 0
            ? "家計簿を選ぶ"
            : "家計簿を作成"}
      </h1>
      {households.length > 0 && (
        <>
          {unavailable && (
            <h2 id={otherHouseholds} className={styles.otherHouseholds}>
              別の家計簿を開く
            </h2>
          )}
          <ul
            aria-labelledby={unavailable ? otherHouseholds : undefined}
            className={`household-options ${styles.options}`}
          >
            {households.map((item) => (
              <li key={item.id}>
                <button
                  className="household-option"
                  type="button"
                  onClick={() => {
                    if (!inFlight.current) onSelect(item.id);
                  }}
                  aria-disabled={pending}
                >
                  <span className="household-avatar" aria-hidden="true">
                    {Array.from(item.name)[0]}
                  </span>
                  <b>{item.name}</b>
                  <ChevronRight aria-hidden="true" />
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      {hasHouseholds ? (
        <details
          className={styles.createDisclosure}
          onToggle={(event) => {
            if (event.currentTarget.open) inputRef.current?.focus();
          }}
        >
          <summary
            aria-disabled={pending}
            onClick={(event) => {
              if (inFlight.current) event.preventDefault();
            }}
          >
            家計簿を追加
          </summary>
          {creationForm}
        </details>
      ) : (
        creationForm
      )}
    </section>
  );
}
