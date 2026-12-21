import { Dialog } from "@base-ui/react/dialog";
import { Pencil, Plus } from "lucide-react";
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
import { SettingsEditorDialog } from "./settings-editor-dialog";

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
  const running = useRef(false);
  const labelInput = useRef<HTMLInputElement>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);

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
    return payer === shared ? "共用口座" : "未確認";
  };
  const closeEditor = () => {
    setDraft(null);
    setError("");
    onFormClean(formId);
  };
  const mutate = async (run: () => Promise<void>) => {
    if (running.current) return;
    running.current = true;
    setPending(true);
    onPendingChange(true);
    setError("");
    try {
      await run();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      running.current = false;
      setPending(false);
      onPendingChange(false);
    }
  };
  const save = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!draft || !draft.label.trim() || pending || unchanged) return;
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
  const original = records?.find((record) => record.id === draft?.id);
  const unchanged =
    !!draft &&
    !!original &&
    original.label === draft.label.trim() &&
    (original.payer === "MEMBER" ? (original.memberId ?? unknown) : original.payer) ===
      draft.payer &&
    (original.usedByMemberId ?? "") === draft.usedByMemberId;
  return (
    <section className={`panel ${settingsStyles.settingsSection}`} hidden={hidden}>
      <div className={`panel-heading ${settingsStyles.panelHeading}`}>
        <h2>決済手段</h2>
        <button
          ref={addButton}
          className="button button-soft"
          type="button"
          disabled={records === null || pending}
          onClick={(event) => {
            setError("");
            trigger.current = event.currentTarget;
            setDraft({ label: "", payer: unknown, usedByMemberId: "" });
          }}
        >
          <Plus size={16} aria-hidden="true" />
          追加
        </button>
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
      {records?.length === 0 && (
        <p className={settingsStyles.settingsEmpty}>登録された決済手段はありません</p>
      )}
      {(records ?? []).length > 0 && (
        <ul className={styles.list}>
          {records?.map((record) => (
            <li key={record.id} className={styles.record}>
              <div className={styles.summary}>
                <strong>{record.label}</strong>
                <span>支払い元: {payerLabel(record.payer, record.memberId)}</span>
                {record.usedByMemberId && <span>利用者: {name(record.usedByMemberId)}</span>}
              </div>
              <button
                className="button icon-button"
                type="button"
                aria-label={`${record.label}を編集`}
                title="決済手段を編集"
                disabled={pending}
                onClick={(event) => {
                  trigger.current = event.currentTarget;
                  setError("");
                  setDraft({
                    id: record.id,
                    label: record.label,
                    payer: record.payer === "MEMBER" ? (record.memberId ?? unknown) : record.payer,
                    usedByMemberId: record.usedByMemberId ?? "",
                  });
                }}
              >
                <Pencil size={16} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {draft && !hidden && (
        <SettingsEditorDialog
          title={draft.id ? "決済ラベルを編集" : "決済ラベルを追加"}
          initialFocus={labelInput}
          finalFocus={() => (trigger.current?.isConnected ? trigger.current : addButton.current)}
          pending={pending}
          onDismiss={closeEditor}
        >
          <form className={settingsStyles.settingsEditor} data-unsaved-id={formId} onSubmit={save}>
            <label>
              ラベル
              <input
                ref={labelInput}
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
                <option value={shared}>共用口座</option>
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
            {error && <InlineError message={error} />}
            <div className={settingsStyles.settingsEditorActions}>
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
              <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                キャンセル
              </Dialog.Close>
              <button
                className="button button-primary"
                type="submit"
                disabled={pending || missingLabel || unchanged}
                aria-describedby={!pending && missingLabel ? labelHintId : undefined}
              >
                {pending ? "保存中…" : unchanged ? "変更なし" : "保存"}
              </button>
            </div>
            {missingLabel && !pending && (
              <small id={labelHintId} className={settingsStyles.actionHint}>
                決済ラベルを入力してください。
              </small>
            )}
          </form>
        </SettingsEditorDialog>
      )}
      <ConfirmDialog
        open={!hidden && pendingDelete !== null}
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
