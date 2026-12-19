import { Check } from "lucide-react";
import { useEffect, useId, useState, type SubmitEvent } from "react";

import {
  readMemberAllocationDefaults,
  readMemberAllocationHistory,
  type Household,
} from "../../../shared/api";
import { errorMessage, formatTokyoDateTimeLocal } from "../../../shared/lib";
import { setMemberAllocationDefaults } from "../api/member-allocation-defaults";

import styles from "./settings-page.module.css";

const FORM_ID = "default-allocation";

type LoadedAllocation = {
  date: string;
  weights: Readonly<Record<string, string>>;
};

export function ManageDefaultAllocationSection({
  household,
  isOwner,
  enabled,
  onNotice,
  onFormClean,
  onPendingChange,
}: {
  household: Household;
  isOwner: boolean;
  enabled: boolean;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onFormClean: (id: string) => void;
  onPendingChange: (pending: boolean) => void;
}) {
  const [date, setDate] = useState(() =>
    formatTokyoDateTimeLocal(new Date().toISOString()).slice(0, 10),
  );
  const [loaded, setLoaded] = useState<LoadedAllocation | null>(null);
  const [draft, setDraft] = useState<LoadedAllocation | null>(null);
  const [loadError, setLoadError] = useState<{
    date: string;
    attempt: number;
    message: string;
  } | null>(null);
  const [retry, setRetry] = useState(0);
  const [saving, setSaving] = useState(false);
  const [historyRevision, setHistoryRevision] = useState(0);

  useEffect(() => {
    if (!date || !enabled) return;
    let active = true;
    void readMemberAllocationDefaults(household.id, date).then(
      (weights) => {
        if (active)
          setLoaded({
            date,
            weights: Object.fromEntries(
              weights.map(({ memberId, weight }) => [memberId, String(weight)]),
            ),
          });
      },
      (error: unknown) => {
        if (active) setLoadError({ date, attempt: retry, message: errorMessage(error) });
      },
    );
    return () => {
      active = false;
    };
  }, [date, enabled, household.id, retry]);

  const ready = loaded?.date === date;
  const editing = draft?.date === date;
  const weights = (editing ? draft.weights : loaded?.weights) ?? {};
  const allocations = household.members.map(({ id }) => ({
    memberId: id,
    weight: Number(weights[id] ?? "0"),
  }));
  const valid =
    allocations.some(({ weight }) => weight > 0) &&
    allocations.every(
      ({ weight }) => Number.isInteger(weight) && weight >= 0 && weight <= 2147483647,
    );
  const error = loadError?.date === date && loadError.attempt === retry ? loadError.message : null;

  const saveHintId = useId();
  const saveHint =
    saving || error
      ? ""
      : !date
        ? "適用開始日を入力してください。"
        : !ready
          ? "標準の負担割合を読み込み中です。"
          : !valid
            ? "0〜2,147,483,647を入力し、少なくとも1人を1以上にしてください。"
            : "";

  const save = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!isOwner || !date || !ready || !valid || saving) return;
    setSaving(true);
    onPendingChange(true);
    try {
      await setMemberAllocationDefaults({
        householdId: household.id,
        effectiveFrom: date,
        allocations: allocations.filter(({ weight }) => weight > 0),
      });
      setLoaded({ date, weights });
      setDraft(null);
      setHistoryRevision((revision) => revision + 1);
      onFormClean(FORM_ID);
      onNotice("標準の負担割合を保存しました", "success");
    } catch (cause) {
      onNotice(errorMessage(cause), "error");
    } finally {
      setSaving(false);
      onPendingChange(false);
    }
  };

  return (
    <section className={`panel ${styles.settingsSection}`} id="default-allocation-settings">
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2>標準の負担割合</h2>
      </div>
      <div className={styles.allocationSettings}>
        <label>
          <span>適用開始日</span>
          <input
            type="date"
            value={date}
            onChange={(event) => {
              setDate(event.target.value);
              setLoaded(null);
              setLoadError(null);
            }}
            disabled={saving || editing}
            required
          />
        </label>
      </div>
      <form
        data-unsaved-id={FORM_ID}
        onSubmit={(event) => {
          void save(event);
        }}
      >
        <div className={styles.allocationSettings} aria-busy={!ready && !error && !!date}>
          {household.members.map((member) => (
            <label key={member.id}>
              <span>{member.displayName}</span>
              <div className="number-field">
                <input
                  inputMode="numeric"
                  value={ready ? (weights[member.id] ?? "0") : ""}
                  disabled={!isOwner || !ready || saving}
                  onChange={(event) =>
                    setDraft({
                      date,
                      weights: {
                        ...weights,
                        [member.id]: event.target.value.replace(/\D/g, "").slice(0, 10),
                      },
                    })
                  }
                />
                <small>比</small>
              </div>
            </label>
          ))}
        </div>
        {error && (
          <div className={styles.settingsSave}>
            <span role="alert">{error}</span>
            <button
              type="button"
              className="button"
              onClick={() => {
                setLoadError(null);
                setRetry((current) => current + 1);
              }}
            >
              再読み込み
            </button>
          </div>
        )}
        {isOwner && (
          <div className={styles.settingsSave}>
            {editing && (
              <button
                type="button"
                className="button"
                disabled={saving}
                onClick={() => {
                  setDraft(null);
                  onFormClean(FORM_ID);
                }}
              >
                変更を破棄
              </button>
            )}
            <button
              className={`button button-primary ${styles.settingsSaveButton}`}
              type="submit"
              disabled={!ready || !valid || saving}
              aria-describedby={saveHint ? saveHintId : undefined}
            >
              <Check size={16} />
              {saving ? "保存中…" : "保存"}
            </button>
          </div>
        )}
        {isOwner && (
          <small id={saveHintId} className={styles.actionHint}>
            {saveHint}
          </small>
        )}
      </form>
      {enabled && <AllocationHistory householdId={household.id} revision={historyRevision} />}
    </section>
  );
}

type History = Awaited<ReturnType<typeof readMemberAllocationHistory>>;

function AllocationHistory({ householdId, revision }: { householdId: string; revision: number }) {
  const [opened, setOpened] = useState(false);
  const [load, setLoad] = useState<{
    revision: number;
    attempt: number;
    result: { rows: History } | { error: string };
  } | null>(null);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    if (!opened) return;
    let active = true;
    void readMemberAllocationHistory(householdId).then(
      (rows) => {
        if (active) setLoad({ revision, attempt: retry, result: { rows } });
      },
      (error: unknown) => {
        if (active) setLoad({ revision, attempt: retry, result: { error: errorMessage(error) } });
      },
    );
    return () => {
      active = false;
    };
  }, [householdId, opened, retry, revision]);
  const result = load?.revision === revision && load.attempt === retry ? load.result : null;

  return (
    <details
      className={styles.settingsHistory}
      onToggle={(event) => setOpened(event.currentTarget.open)}
    >
      <summary>負担割合の履歴</summary>
      {!result ? (
        <output>読み込み中…</output>
      ) : "error" in result ? (
        <div className={styles.dataActions}>
          <p role="alert">{result.error}</p>
          <button
            type="button"
            className="button button-soft"
            onClick={() => setRetry((count) => count + 1)}
          >
            再試行
          </button>
        </div>
      ) : result.rows.length ? (
        <ul className={styles.historyRows}>
          {result.rows.map(({ effectiveFrom, version, allocations }) => (
            <li key={version}>
              <time dateTime={effectiveFrom}>{effectiveFrom}</time>
              <ul>
                {allocations.map(({ memberId, memberName, weight }) => (
                  <li key={memberId}>
                    {memberName} {weight}
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ul>
      ) : (
        <p>履歴なし</p>
      )}
    </details>
  );
}
