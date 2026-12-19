import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog, InlineError, LoadingState } from "../../../shared/ui";
import {
  deletePaymentIdentifier,
  readPaymentIdentifiers,
  savePaymentIdentifier,
  type Identifier,
} from "../api/payment-identifiers";

import styles from "./manage-payment-identifiers.module.css";
import settingsStyles from "./settings-page.module.css";

const formId = "payment-identifier";
const unknown = "UNKNOWN";
const shared = "SHARED";

type Draft = {
  id?: string;
  label: string;
  payer: string;
  usedByMemberId: string;
};

export function ManagePaymentIdentifiers({
  household,
  hidden,
  onFormClean,
  onPendingChange,
}: {
  household: Household;
  hidden: boolean;
  onFormClean: (id: string) => void;
  onPendingChange: (pending: boolean) => void;
}) {
  const [records, setRecords] = useState<readonly Identifier[] | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [pendingDelete, setPendingDelete] = useState<Identifier | null>(null);
  const [loadError, setLoadError] = useState("");
  const [error, setError] = useState("");
  const requestId = useRef(0);
  const [pending, setPending] = useState(false);

  const load = useCallback(() => {
    const request = ++requestId.current;
    void readPaymentIdentifiers(household.id).then(
      (values) => {
        if (request !== requestId.current) return;
        setLoadError("");
        setRecords(values);
      },
      (reason: unknown) => {
        if (request === requestId.current) setLoadError(errorMessage(reason));
      },
    );
  }, [household.id]);

  const cancelLoads = useCallback(() => {
    requestId.current++;
  }, []);

  useEffect(() => {
    if (hidden) return;
    load();
    return cancelLoads;
  }, [cancelLoads, hidden, load]);

  const name = (id: string | null | undefined) =>
    id
      ? (household.members.find((member) => member.id === id)?.displayName ?? "退会したメンバー")
      : "";
  const payerLabel = (payer: Identifier["payer"], id: string | null | undefined) => {
    if (payer === "MEMBER") return name(id);
    return payer === shared ? "共用" : "未確認";
  };
  const closeEditor = () => {
    setDraft(null);
    setError("");
    onFormClean(formId);
  };
  const mutate = async (run: () => Promise<void>) => {
    setPending(true);
    onPendingChange(true);
    setError("");
    try {
      await run();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setPending(false);
      onPendingChange(false);
    }
  };
  const save = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!draft || !draft.label.trim() || pending) return;
    void mutate(async () => {
      const payer = draft.payer === shared || draft.payer === unknown ? draft.payer : "MEMBER";
      const identifier = await savePaymentIdentifier({
        id: draft.id,
        householdId: household.id,
        label: draft.label.trim(),
        payer,
        memberId: payer === "MEMBER" ? draft.payer : null,
        usedByMemberId: draft.usedByMemberId || null,
      });
      setRecords((old) =>
        draft.id
          ? (old ?? []).map((record) => (record.id === identifier.id ? identifier : record))
          : [...(old ?? []), identifier],
      );
      closeEditor();
    });
  };

  const labelHintId = useId();
  const missingLabel = !!draft && !draft.label.trim();
  return (
    <section className={`panel ${settingsStyles.settingsSection}`} hidden={hidden}>
      <div className={`panel-heading ${settingsStyles.panelHeading}`}>
        <h2>決済ラベル</h2>
        {!draft && (
          <button
            className="button button-soft"
            type="button"
            disabled={records === null || pending}
            onClick={() => {
              setError("");
              setDraft({ label: "", payer: unknown, usedByMemberId: "" });
            }}
          >
            追加
          </button>
        )}
      </div>
      {loadError ? (
        <>
          <InlineError message={loadError} />
          <button
            className="text-button"
            type="button"
            onClick={() => {
              setLoadError("");
              load();
            }}
          >
            再試行
          </button>
        </>
      ) : records === null ? (
        <LoadingState label="決済ラベルを読み込んでいます" compact />
      ) : null}
      {error && <InlineError message={error} />}
      {(records ?? []).length > 0 && (
        <ul className={styles.list}>
          {records?.map((record) => (
            <li key={record.id} className={styles.record}>
              <div className={styles.summary}>
                <strong>{record.label}</strong>
                <span>
                  {payerLabel(record.payer, record.memberId)}
                  {record.usedByMemberId && `・利用者 ${name(record.usedByMemberId)}`}
                </span>
              </div>
              <button
                className="text-button"
                type="button"
                aria-label={`${record.label}を編集`}
                disabled={pending || draft !== null}
                onClick={() => {
                  setError("");
                  setDraft({
                    id: record.id,
                    label: record.label,
                    payer: record.payer === "MEMBER" ? (record.memberId ?? unknown) : record.payer,
                    usedByMemberId: record.usedByMemberId ?? "",
                  });
                }}
              >
                編集
              </button>
            </li>
          ))}
        </ul>
      )}
      {draft && (
        <form className={styles.form} data-unsaved-id={formId} onSubmit={save}>
          <label>
            ラベル
            <input
              value={draft.label}
              required
              maxLength={120}
              disabled={pending}
              onChange={(event) => setDraft({ ...draft, label: event.currentTarget.value })}
            />
          </label>
          <label>
            支払い元
            <select
              value={draft.payer}
              disabled={pending}
              onChange={(event) => setDraft({ ...draft, payer: event.currentTarget.value })}
            >
              <option value={unknown}>未確認</option>
              <option value={shared}>共用</option>
              {draft.payer !== unknown &&
                draft.payer !== shared &&
                !household.members.some((member) => member.id === draft.payer) && (
                  <option value={draft.payer} disabled>
                    退会したメンバー
                  </option>
                )}
              {household.members.map((member) => (
                <option key={member.id} value={member.id}>
                  {member.displayName}
                </option>
              ))}
            </select>
          </label>
          <label>
            利用者
            <select
              value={draft.usedByMemberId}
              disabled={pending}
              onChange={(event) =>
                setDraft({ ...draft, usedByMemberId: event.currentTarget.value })
              }
            >
              <option value="">指定なし</option>
              {draft.usedByMemberId &&
                !household.members.some((member) => member.id === draft.usedByMemberId) && (
                  <option value={draft.usedByMemberId} disabled>
                    退会したメンバー
                  </option>
                )}
              {household.members.map((member) => (
                <option key={member.id} value={member.id}>
                  {member.displayName}
                </option>
              ))}
            </select>
          </label>
          <div className={styles.actions}>
            {draft.id && (
              <button
                className="text-button"
                type="button"
                disabled={pending}
                onClick={() => {
                  setPendingDelete(records?.find((record) => record.id === draft.id) ?? null);
                }}
              >
                削除
              </button>
            )}
            <button
              className="button button-soft"
              type="button"
              disabled={pending}
              onClick={closeEditor}
            >
              キャンセル
            </button>
            <button
              className="button button-primary"
              type="submit"
              disabled={pending || missingLabel}
              aria-describedby={!pending && missingLabel ? labelHintId : undefined}
            >
              {pending ? "保存中…" : "保存"}
            </button>
          </div>
          <small id={labelHintId} className={`${styles.actionHint} ${settingsStyles.actionHint}`}>
            {!pending && missingLabel ? "決済ラベルを入力してください。" : ""}
          </small>
        </form>
      )}
      <ConfirmDialog
        open={pendingDelete !== null}
        onOpenChange={(open) => {
          if (!open) setPendingDelete(null);
        }}
        title="決済ラベルの削除"
        description={pendingDelete ? `「${pendingDelete.label}」を削除します。` : ""}
        confirmLabel="削除"
        tone="danger"
        confirmDisabled={pending}
        onConfirm={() => {
          if (!pendingDelete) return;
          const { id } = pendingDelete;
          setPendingDelete(null);
          void mutate(async () => {
            await deletePaymentIdentifier(household.id, id);
            setRecords((old) => (old ?? []).filter((record) => record.id !== id));
            closeEditor();
          });
        }}
      />
    </section>
  );
}
