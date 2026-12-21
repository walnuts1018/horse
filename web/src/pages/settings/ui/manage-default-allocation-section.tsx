import { Check } from "lucide-react";
import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import {
  readMemberAllocationDefaults,
  readMemberAllocationHistory,
  type Household,
} from "../../../shared/api";
import { errorMessage, formatTokyoDateTimeLocal } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui";
import {
  changeAllocationSchedule,
  readScheduledAllocations,
} from "../api/member-allocation-defaults";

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
  const [target, setTarget] = useState<HistoryRow | null>(null);
  const [cancelling, setCancelling] = useState<HistoryRow | null>(null);
  const [loaded, setLoaded] = useState<LoadedAllocation | null>(null);
  const [draft, setDraft] = useState<Weights | null>(null);
  const [retry, setRetry] = useState(0);
  const [saving, setSaving] = useState(false);
  const [historyRevision, setHistoryRevision] = useState(0);
  const running = useRef(false);
  const formDate = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!date || !enabled || target) return;
    let active = true;
    const lookup = { householdId: household.id, date, attempt: retry, revision: historyRevision };
    void readMemberAllocationDefaults(lookup.householdId, lookup.date).then(
      (weights) => {
        if (active) setLoaded({ ...lookup, result: { weights: toWeights(weights) } });
      },
      (error: unknown) => {
        if (active) setLoaded({ ...lookup, result: { error: errorMessage(error) } });
      },
    );
    return () => {
      active = false;
    };
  }, [date, enabled, household.id, retry, target, historyRevision]);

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
            ? "0〜2,147,483,647を入力し、少なくとも1人を1以上にしてください。"
            : !changed
              ? "負担割合に変更がありません。"
              : "";
  const dateLocked = draft !== null && target === null;

  const reset = () => {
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
      onNotice(errorMessage(cause), "error");
      setCancelling(null);
      setHistoryRevision((revision) => revision + 1);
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
        <h2>標準の負担割合</h2>
        {target && <span>{target.effectiveFrom}の設定を編集</span>}
      </div>
      <form data-unsaved-id={FORM_ID} onSubmit={submit}>
        <div className={styles.allocationSettings}>
          <label>
            <span>適用開始日</span>
            <input
              ref={formDate}
              type="date"
              value={date}
              min={isOwner && !target ? today : undefined}
              className={styles.allocationDate}
              onChange={(event) => {
                setDate(event.target.value);
                setLoaded(null);
              }}
              disabled={saving || (draft !== null && !target)}
              aria-describedby={draft !== null && !target ? saveHintId : undefined}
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
                  disabled={!isOwner || !ready || saving}
                  aria-invalid={
                    draft !== null &&
                    !(
                      allocationWeight(weights[member.id] ?? "") >= 0 &&
                      allocationWeight(weights[member.id] ?? "") <= 2147483647
                    )
                  }
                  onChange={(event) => setDraft({ ...weights, [member.id]: event.target.value })}
                />
                <small aria-hidden="true">比</small>
              </span>
            </label>
          ))}
        </div>
        {loadError && (
          <div className={styles.settingsSave}>
            <span role="alert">{loadError}</span>
            <button type="button" className="button" onClick={() => setRetry((count) => count + 1)}>
              再読み込み
            </button>
          </div>
        )}
        {isOwner && (
          <div className={styles.settingsSave}>
            {(draft || target) && (
              <button type="button" className="button" disabled={saving} onClick={reset}>
                変更を破棄
              </button>
            )}
            <button
              className={"button button-primary " + styles.settingsSaveButton}
              type="submit"
              disabled={!ready || !valid || !validDate || !changed || saving}
              aria-describedby={saveHint ? saveHintId : undefined}
            >
              <Check size={16} />
              {saving ? "保存中…" : target ? "変更を保存" : "新しい割合を追加"}
            </button>
          </div>
        )}
        {isOwner && (
          <small id={saveHintId} className={styles.actionHint}>
            {saveHint || (dateLocked ? "日付を選び直すには、変更を破棄してください。" : "")}
          </small>
        )}
      </form>
      <AllocationHistory
        householdId={household.id}
        enabled={enabled}
        revision={historyRevision}
        canManage={isOwner && !saving && draft === null && target === null}
        onEdit={(row) => {
          setLoaded(null);
          setTarget(row);
          setDate(row.effectiveFrom);
          formDate.current?.focus();
        }}
        onCancel={setCancelling}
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
      />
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
  onEdit: (row: HistoryRow) => void;
  onCancel: (row: HistoryRow) => void;
}) {
  const [opened, setOpened] = useState(false);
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
    if (!enabled || !opened) return;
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
  }, [enabled, householdId, opened, retry, revision]);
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
          {result.rows.map((row) => {
            const { effectiveFrom, version, allocations } = row;
            const scheduled = result.scheduled.some(
              (entry) =>
                entry.effective_from === effectiveFrom && entry.version === String(version),
            );
            return (
              <li key={version}>
                <time dateTime={effectiveFrom}>{effectiveFrom}</time>
                <ul>
                  {allocations.map(({ memberId, memberName, weight }) => (
                    <li key={memberId}>
                      <span>{memberName}</span>
                      <strong>{weight}</strong>
                    </li>
                  ))}
                </ul>
                {scheduled && (
                  <div className={styles.historyActions}>
                    <span>適用予定</span>
                    {canManage && (
                      <>
                        <button
                          type="button"
                          className="text-button"
                          aria-label={effectiveFrom + "の適用予定を編集"}
                          onClick={() => onEdit(row)}
                        >
                          編集
                        </button>
                        <button
                          type="button"
                          className="text-button"
                          aria-label={effectiveFrom + "の適用予定を取り消す"}
                          onClick={() => onCancel(row)}
                        >
                          取り消す
                        </button>
                      </>
                    )}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      ) : (
        <p>履歴なし</p>
      )}
    </details>
  );
}
