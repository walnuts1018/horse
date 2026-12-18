import { ChevronRight, Plus } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { isValidHouseholdName } from "../../../entities/household";
import { errorMessage } from "../../../shared/lib";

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
        <p className="auth-copy">共有する家計簿</p>
        <a className="button button-primary button-wide" href={loginHref}>
          ログイン <ChevronRight size={18} aria-hidden="true" />
        </a>
        {pendingInvitation && <p>ログイン後に招待を確認できます</p>}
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
  onSelect,
  onCreated,
  onCreate,
}: {
  households: Array<{ id: string; name: string }>;
  onSelect: (id: string) => void;
  onCreated: (created: { id: string; name: string }) => void;
  onCreate: (name: string) => Promise<{ id: string; name: string }>;
}) {
  const [name, setName] = useState("");
  const [creationError, setCreationError] = useState("");
  const [pending, setPending] = useState(false);
  const inFlight = useRef(false);
  const invalidName = !!name.trim() && !isValidHouseholdName(name);
  const create = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const value = name.trim();
    if (inFlight.current || !isValidHouseholdName(value)) return;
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
  return (
    <section className="welcome-panel">
      <h1>家計簿</h1>
      {households.length > 0 && (
        <div className="household-options">
          {households.map((item) => (
            <button
              key={item.id}
              className="household-option"
              type="button"
              onClick={() => onSelect(item.id)}
            >
              <span className="household-avatar">{item.name.slice(0, 1)}</span>
              <b>{item.name}</b>
              <ChevronRight />
            </button>
          ))}
        </div>
      )}
      <form className="create-household" onSubmit={create}>
        <label>
          家計簿名
          <input
            value={name}
            onChange={(event) => setName(event.currentTarget.value)}
            aria-invalid={invalidName}
            aria-describedby={invalidName ? "initial-household-name-error" : undefined}
            disabled={pending}
            required
          />
        </label>
        <button
          className="button button-primary"
          type="submit"
          disabled={pending || !isValidHouseholdName(name)}
        >
          家計簿を作成 <Plus size={16} aria-hidden="true" />
        </button>
        {invalidName && (
          <output id="initial-household-name-error" className="inline-error" role="alert">
            家計簿名が長すぎます
          </output>
        )}
        {creationError && <output className="inline-error">{creationError}</output>}
      </form>
    </section>
  );
}
