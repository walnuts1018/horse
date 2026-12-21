import { Dialog } from "@base-ui/react/dialog";
import { Plus } from "lucide-react";
import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import {
  readMemberAllocationDefaults,
  readMemberAllocationHistory,
  type Household,
} from "../../../shared/api";
import { errorMessage, formatTokyoDateTimeLocal } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  changeAllocationSchedule,
  readScheduledAllocations,
} from "../api/member-allocation-defaults";
import { SettingsEditorDialog } from "./settings-editor-dialog";

import styles from "./settings-page.module.css";

const FORM_ID = "default-allocation";

type Weights = Readonly<Record<string, string>>;
type LoadedAllocation = {
  householdId: string;
  date: string;
  attempt: number;
  revision: number;
  result: { weights: Weights } | { error: string };
};
type History = Awaited<ReturnType<typeof readMemberAllocationHistory>>;
type HistoryRow = History[number];

function scheduleTarget(row: HistoryRow) {
  return { original_date: row.effectiveFrom, expected_version: String(row.version) };
}

function toWeights(entries: ReadonlyArray<{ memberId: string; weight: number }>): Weights {
  return Object.fromEntries(entries.map(({ memberId, weight }) => [memberId, String(weight)]));
}

function allocationWeight(value: string) {
  const text = value.normalize("NFKC").trim();
  return /^[0-9]*$/.test(text) ? Number(text) : Number.NaN;
}

function sameRatio(
  allocations: ReadonlyArray<{ memberId: string; weight: number }>,
  original: Weights,
) {
  const positive = allocations.filter(({ weight }) => weight > 0 && Number.isSafeInteger(weight));
  const existing = Object.values(original)
    .map(Number)
    .filter((weight) => weight > 0);
  if (positive.length !== existing.length) return false;
  const a = positive.reduce((sum, { weight }) => sum + BigInt(weight), 0n);
  const b = existing.reduce((sum, weight) => sum + BigInt(weight), 0n);
  return positive.every(
    ({ memberId, weight }) => BigInt(weight) * b === BigInt(original[memberId] ?? "0") * a,
  );
}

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
  const [today] = useState(() => formatTokyoDateTimeLocal(new Date().toISOString()).slice(0, 10));
  const [date, setDate] = useState(today);
  const [editorOpen, setEditorOpen] = useState(false);
  const [target, setTarget] = useState<HistoryRow | null>(null);
  const [cancelling, setCancelling] = useState<HistoryRow | null>(null);
  const [loaded, setLoaded] = useState<LoadedAllocation | null>(null);
  const [current, setCurrent] = useState<{ revision: number; weights: Weights } | null>(null);
  const [draft, setDraft] = useState<Weights | null>(null);
  const [retry, setRetry] = useState(0);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [historyRevision, setHistoryRevision] = useState(0);
  const running = useRef(false);
  const formDate = useRef<HTMLInputElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const editorTrigger = useRef<HTMLElement>(null);
  const currentWeights = current?.revision === historyRevision ? current.weights : null;

  useEffect(() => {
    if (!date || !enabled || target) return;
    let active = true;
    const lookup = { householdId: household.id, date, attempt: retry, revision: historyRevision };
    void readMemberAllocationDefaults(lookup.householdId, lookup.date).then(
      (weights) => {
        if (!active) return;
        const result = { weights: toWeights(weights) };
        setLoaded({ ...lookup, result });
        if (lookup.date === today) setCurrent({ revision: lookup.revision, ...result });
      },
      (error: unknown) => {
        if (active) setLoaded({ ...lookup, result: { error: errorMessage(error) } });
      },
    );
    return () => {
      active = false;
    };
  }, [date, enabled, household.id, retry, target, historyRevision, today]);

  const activeLoad =
    loaded?.householdId === household.id &&
    loaded.date === date &&
    loaded.attempt === retry &&
    loaded.revision === historyRevision
      ? loaded.result
      : null;
  const loadError = activeLoad && "error" in activeLoad ? activeLoad.error : null;
  const loadedWeights = activeLoad && "weights" in activeLoad ? activeLoad.weights : null;
  const ready = target !== null || loadedWeights !== null;
  const original = (target ? toWeights(target.allocations) : loadedWeights) ?? {};
  const weights = draft ?? original;
  const allocations = household.members.map(({ id }) => ({
    memberId: id,
    weight: allocationWeight(weights[id] ?? ""),
  }));
  const valid =
    allocations.some(({ weight }) => weight > 0) &&
    allocations.every(
      ({ weight }) => Number.isInteger(weight) && weight >= 0 && weight <= 2147483647,
    );
  const changed =
    (target !== null && date !== target.effectiveFrom) || !sameRatio(allocations, original);
  const validDate = Boolean(date) && (target ? date > today : date >= today);

  const saveHintId = useId();
  const saveHint =
    saving || loadError
      ? ""
      : !validDate
        ? "適用できる日付を入力してください。"
        : !ready
          ? "標準の負担割合を読み込み中です。"
          : !valid
            ? "整数で入力し、少なくとも1人を1以上にしてください。"
            : "";

  const reset = () => {
    setEditorOpen(false);
    setSaveError("");
    setDraft(null);
    setTarget(null);
    setDate(today);
    setLoaded(null);
    setRetry((count) => count + 1);
    onFormClean(FORM_ID);
  };

  const update = async (action: Parameters<typeof changeAllocationSchedule>[1]) => {
    if (!isOwner || running.current) return;
    running.current = true;
    setSaving(true);
    setSaveError("");
    onPendingChange(true);
    try {
      await changeAllocationSchedule(household.id, action);
      setHistoryRevision((revision) => revision + 1);
      reset();
      setCancelling(null);
      onNotice(
        action.action === "cancel"
          ? "適用予定を取り消しました。"
          : "標準の負担割合を保存しました。",
        "success",
      );
    } catch (cause) {
      setSaveError(errorMessage(cause));
    } finally {
      running.current = false;
      setSaving(false);
      onPendingChange(false);
    }
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!isOwner || !validDate || !ready || !valid || !changed || saving) return;
    const values = {
      effective_from: date,
      allocations: allocations
        .filter(({ weight }) => weight > 0)
        .map(({ memberId, weight }) => ({ member_id: memberId, weight })),
    };
    void update(
      target
        ? { action: "revise", ...scheduleTarget(target), ...values }
        : { action: "create", ...values },
    );
  };

  return (
    <section className={"panel " + styles.settingsSection} id="default-allocation-settings">
      <div className={"panel-heading " + styles.panelHeading}>
        <h2>既定の負担割合</h2>
        {isOwner && (
          <button
            type="button"
            ref={addButton}
            className="button button-soft"
            disabled={saving}
            onClick={(event) => {
              editorTrigger.current = event.currentTarget;
              setEditorOpen(true);
            }}
          >
            <Plus size={16} aria-hidden="true" />
            割合を変更
          </button>
        )}
      </div>
      {currentWeights ? (
        Object.values(currentWeights).some((weight) => Number(weight) > 0) ? (
          <dl className={styles.currentAllocation}>
            {household.members.map(({ id, displayName }) => (
              <div key={id}>
                <dt>{displayName}</dt>
                <dd>{Number(currentWeights[id] ?? 0).toLocaleString("ja-JP")}</dd>
              </div>
            ))}
          </dl>
        ) : (
          <p className={styles.settingsEmpty}>既定の負担割合はありません</p>
        )
      ) : loadError && !editorOpen ? (
        <div className={styles.dataActions}>
          <p role="alert">{loadError}</p>
          <button
            type="button"
            className="button button-soft"
            onClick={() => setRetry((n) => n + 1)}
          >
            再試行
          </button>
        </div>
      ) : !editorOpen ? (
        <output>読み込み中…</output>
      ) : null}
      {enabled && isOwner && editorOpen && (
        <SettingsEditorDialog
          title={target ? "適用予定を編集" : "既定の負担割合を変更"}
          initialFocus={formDate}
          finalFocus={() =>
            editorTrigger.current?.isConnected ? editorTrigger.current : addButton.current
          }
          pending={saving}
          onDismiss={reset}
        >
          <form data-unsaved-id={FORM_ID} onSubmit={submit}>
            <div className={styles.allocationSettings}>
              <label>
                <span>適用開始日</span>
                <input
                  ref={formDate}
                  type="date"
                  value={date}
                  min={target ? undefined : today}
                  className={styles.allocationDate}
                  onChange={(event) => {
                    setDate(event.target.value);
                    setLoaded(null);
                  }}
                  disabled={saving}
                  required
                />
              </label>
            </div>
            <div className={styles.allocationSettings} aria-busy={!ready && !loadError && !!date}>
              {household.members.map((member) => (
                <label key={member.id}>
                  <span>{member.displayName}</span>
                  <span className={"number-field " + styles.allocationWeightField}>
                    <input
                      inputMode="numeric"
                      placeholder="0"
                      value={ready || draft !== null ? (weights[member.id] ?? "0") : ""}
                      disabled={!ready || saving}
                      aria-invalid={
                        draft !== null &&
                        !(
                          allocationWeight(weights[member.id] ?? "") >= 0 &&
                          allocationWeight(weights[member.id] ?? "") <= 2147483647
                        )
                      }
                      onChange={(event) =>
                        setDraft({ ...weights, [member.id]: event.target.value })
                      }
                    />
                    <small aria-hidden="true">比</small>
                  </span>
                </label>
              ))}
            </div>
            {loadError && (
              <div className={styles.settingsSave}>
                <span role="alert">{loadError}</span>
                <button
                  type="button"
                  className="button"
                  onClick={() => setRetry((count) => count + 1)}
                >
                  再読み込み
                </button>
              </div>
            )}
            {saveError && <InlineError message={saveError} />}
            <div className={styles.settingsEditorActions}>
              <Dialog.Close type="button" className="button button-soft" disabled={saving}>
                キャンセル
              </Dialog.Close>
              <button
                className="button button-primary"
                type="submit"
                disabled={!ready || !valid || !validDate || !changed || saving}
                aria-describedby={saveHint ? saveHintId : undefined}
              >
                {saving ? "保存中…" : target || date === today ? "保存" : "予約する"}
              </button>
            </div>
            <small id={saveHintId} className={styles.actionHint}>
              {saveHint}
            </small>
          </form>
        </SettingsEditorDialog>
      )}
      <AllocationHistory
        householdId={household.id}
        enabled={enabled}
        revision={historyRevision}
        canManage={isOwner}
        onEdit={(row, trigger) => {
          editorTrigger.current = trigger;
          setTarget(row);
          setDate(row.effectiveFrom);
          setEditorOpen(true);
        }}
        onCancel={(row) => {
          setSaveError("");
          setCancelling(row);
        }}
      />
      <ConfirmDialog
        open={enabled && cancelling !== null}
        onOpenChange={(open) => {
          if (!open && !saving) setCancelling(null);
        }}
        title="適用予定を取り消す"
        description={
          cancelling
            ? cancelling.effectiveFrom +
              "から適用する設定を取り消します。登録済みの会計の負担割合は変わりません。"
            : ""
        }
        confirmLabel={saving ? "取消中…" : "取り消す"}
        tone="danger"
        confirmDisabled={saving}
        cancelDisabled={saving}
        onConfirm={() => {
          if (cancelling) void update({ action: "cancel", ...scheduleTarget(cancelling) });
        }}
      >
        {saveError && <InlineError message={saveError} />}
      </ConfirmDialog>
    </section>
  );
}

function AllocationHistory({
  householdId,
  enabled,
  revision,
  canManage,
  onEdit,
  onCancel,
}: {
  householdId: string;
  enabled: boolean;
  revision: number;
  canManage: boolean;
  onEdit: (row: HistoryRow, trigger: HTMLButtonElement) => void;
  onCancel: (row: HistoryRow) => void;
}) {
  const [load, setLoad] = useState<{
    revision: number;
    attempt: number;
    result:
      | {
          rows: History;
          scheduled: Awaited<ReturnType<typeof readScheduledAllocations>>;
        }
      | { error: string };
  } | null>(null);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    let active = true;
    void Promise.all([
      readMemberAllocationHistory(householdId),
      readScheduledAllocations(householdId),
    ]).then(
      ([rows, scheduled]) => {
        if (active) setLoad({ revision, attempt: retry, result: { rows, scheduled } });
      },
      (error: unknown) => {
        if (active) setLoad({ revision, attempt: retry, result: { error: errorMessage(error) } });
      },
    );
    return () => {
      active = false;
    };
  }, [enabled, householdId, retry, revision]);
  const result = load?.result ?? null;
  const updating = load?.revision !== revision || load.attempt !== retry;

  const scheduledRows =
    result && "rows" in result
      ? result.rows.filter((row) =>
          result.scheduled.some(
            (entry) =>
              entry.effective_from === row.effectiveFrom && entry.version === String(row.version),
          ),
        )
      : [];
  const historyRows =
    result && "rows" in result ? result.rows.filter((row) => !scheduledRows.includes(row)) : [];

  function renderRows(rows: History, scheduled: boolean) {
    return (
      <ul className={styles.historyRows}>
        {rows.map((row) => (
          <li key={row.version}>
            <time dateTime={row.effectiveFrom}>{row.effectiveFrom.replaceAll("-", "/")}</time>
            <ul>
              {row.allocations.map(({ memberId, memberName, weight }) => (
                <li key={memberId}>
                  <span>{memberName}</span>
                  <strong>{weight.toLocaleString("ja-JP")}</strong>
                </li>
              ))}
            </ul>
            {scheduled && canManage && (
              <div className={styles.historyActions}>
                <button
                  type="button"
                  className="text-button"
                  aria-label={row.effectiveFrom + "の適用予定を編集"}
                  disabled={updating}
                  onClick={(event) => onEdit(row, event.currentTarget)}
                >
                  編集
                </button>
                <button
                  type="button"
                  className="text-button"
                  aria-label={row.effectiveFrom + "の適用予定を取り消す"}
                  disabled={updating}
                  onClick={() => onCancel(row)}
                >
                  取り消す
                </button>
              </div>
            )}
          </li>
        ))}
      </ul>
    );
  }

  if (!result) return null;
  if ("error" in result) {
    return (
      <div className={styles.dataActions}>
        <p role="alert">{result.error}</p>
        <button
          type="button"
          className="button button-soft"
          onClick={() => setRetry((count) => count + 1)}
        >
          履歴を再読み込み
        </button>
      </div>
    );
  }
  return (
    <div className={styles.allocationSchedule}>
      {scheduledRows.length > 0 && (
        <section>
          <h3>適用予定</h3>
          {renderRows(scheduledRows, true)}
        </section>
      )}
      {historyRows.length > 0 && (
        <details className={styles.settingsHistory}>
          <summary>負担割合の履歴</summary>
          {renderRows(historyRows, false)}
        </details>
      )}
    </div>
  );
}
