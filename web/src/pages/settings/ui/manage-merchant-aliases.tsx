import { Dialog } from "@base-ui/react/dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowRight, Pencil, Plus } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  changeMerchantAliases,
  merchantAliasQueryKey,
  readMerchantAliases,
  type MerchantAlias,
} from "../api/merchant-aliases";
import { SettingsEditorDialog } from "./settings-editor-dialog";

import css from "./merchant-aliases.module.css";
import styles from "./settings-page.module.css";

export function ManageMerchantAliases({
  householdId,
  enabled,
  onClean,
  onPending,
}: {
  householdId: string;
  enabled: boolean;
  onClean: () => void;
  onPending: (pending: boolean) => void;
}) {
  const queryClient = useQueryClient();
  const queryKey = merchantAliasQueryKey(householdId);
  const aliases = useQuery({
    queryKey,
    enabled,
    queryFn: ({ signal }) => readMerchantAliases(householdId, signal),
  });
  const [aliasName, setAliasName] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [editing, setEditing] = useState<MerchantAlias | null>(null);
  const [open, setOpen] = useState(false);
  const [remove, setRemove] = useState(false);
  const [removeError, setRemoveError] = useState("");
  const addButton = useRef<HTMLButtonElement>(null);
  const editorTrigger = useRef<HTMLButtonElement>(null);
  const aliasInput = useRef<HTMLInputElement>(null);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState("");
  const displayNameInput = useRef<HTMLInputElement>(null);
  const running = useRef(false);

  const reset = () => {
    setOpen(false);
    setRemove(false);
    setError("");
    setAliasName("");
    setDisplayName("");
    setEditing(null);
    onClean();
  };
  const change = async (command: Parameters<typeof changeMerchantAliases>[1]) => {
    if (running.current) return;
    running.current = true;
    setPending(true);
    onPending(true);
    setError("");
    setRemoveError("");
    setNotice("");
    try {
      const result = await changeMerchantAliases(householdId, command);
      queryClient.setQueryData(queryKey, result);
      void queryClient.invalidateQueries({ queryKey: ["merchant-spending", householdId] });
      if (command.action === "save" || editing?.alias_name === command.alias_name) reset();
      setNotice(
        command.action === "save" ? "店舗の別表記を保存しました。" : "登録を解除しました。",
      );
    } catch (reason) {
      const message = reason instanceof Error ? reason.message : "保存できませんでした。";
      if (command.action === "remove") setRemoveError(message);
      else setError(message);
    } finally {
      running.current = false;
      setPending(false);
      onPending(false);
    }
  };
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const aliasNameValue = aliasName.trim();
    const displayNameValue = displayName.trim();
    if (unchanged) return;
    if (!aliasNameValue || !displayNameValue || aliasNameValue === displayNameValue) {
      setError("別表記と集計名に異なる店舗名を入力してください。");
      displayNameInput.current?.focus();
      return;
    }
    void change({
      action: "save",
      alias_name: aliasNameValue,
      display_name: displayNameValue,
      expected_display_name: editing?.display_name,
    });
  };

  const unchanged = editing !== null && editing.display_name === displayName.trim();

  return (
    <section className={"panel " + styles.settingsSection} hidden={!enabled}>
      <div className={"panel-heading " + styles.panelHeading}>
        <h2>店舗の別表記</h2>
        {aliases.isSuccess && (
          <button
            ref={addButton}
            type="button"
            className="button button-soft"
            disabled={pending}
            onClick={(event) => {
              editorTrigger.current = event.currentTarget;
              setNotice("");
              setOpen(true);
            }}
          >
            <Plus size={16} aria-hidden="true" />
            追加
          </button>
        )}
      </div>
      {aliases.isPending ? (
        <output>読み込み中…</output>
      ) : aliases.isError ? (
        <div>
          <InlineError message="店舗の設定を読み込めませんでした。" />
          <button
            type="button"
            className="button button-soft"
            onClick={() => void aliases.refetch()}
          >
            再読み込み
          </button>
        </div>
      ) : (
        <>
          {aliases.data.length === 0 ? (
            <p className={styles.settingsEmpty}>登録された別表記はありません</p>
          ) : (
            <ul className={css.aliases} aria-label="登録済みの別表記">
              {aliases.data.map((entry) => (
                <li key={entry.alias_name}>
                  <div className={css.names}>
                    <strong>{entry.display_name}</strong>
                    <span className={css.aliasName}>
                      <ArrowRight size={14} aria-hidden="true" />
                      別表記:
                      {entry.alias_name}
                    </span>
                  </div>
                  <div className={css.actions}>
                    <button
                      type="button"
                      className="button icon-button"
                      aria-label={entry.alias_name + "の集計名を編集"}
                      title="集計名を編集"
                      disabled={pending}
                      onClick={(event) => {
                        editorTrigger.current = event.currentTarget;
                        setError("");
                        setNotice("");
                        setEditing(entry);
                        setAliasName(entry.alias_name);
                        setDisplayName(entry.display_name);
                        setOpen(true);
                      }}
                    >
                      <Pencil size={16} aria-hidden="true" />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
          {notice && <output>{notice}</output>}
          {open && enabled && (
            <SettingsEditorDialog
              title={editing ? "店舗の別表記を編集" : "店舗の別表記を追加"}
              initialFocus={editing ? displayNameInput : aliasInput}
              finalFocus={() =>
                editorTrigger.current?.isConnected ? editorTrigger.current : addButton.current
              }
              pending={pending}
              onDismiss={reset}
            >
              <form
                className={styles.settingsEditor}
                onSubmit={submit}
                data-unsaved-id="merchant-aliases"
              >
                {editing ? (
                  <div className={css.staticAlias}>
                    <span>別表記</span>
                    <strong>{editing.alias_name}</strong>
                  </div>
                ) : (
                  <label>
                    別表記
                    <input
                      ref={aliasInput}
                      value={aliasName}
                      maxLength={200}
                      required
                      readOnly={pending}
                      onChange={(event) => setAliasName(event.currentTarget.value)}
                    />
                  </label>
                )}
                <label>
                  集計名
                  <input
                    ref={displayNameInput}
                    value={displayName}
                    maxLength={200}
                    required
                    readOnly={pending}
                    onChange={(event) => setDisplayName(event.currentTarget.value)}
                  />
                </label>
                {error && <InlineError message={error} />}
                <div className={styles.settingsEditorActions}>
                  {editing && (
                    <button
                      type="button"
                      className="button button-danger-outline"
                      disabled={pending}
                      onClick={() => {
                        setRemoveError("");
                        setRemove(true);
                      }}
                    >
                      登録を解除
                    </button>
                  )}
                  <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                    キャンセル
                  </Dialog.Close>
                  <button
                    type="submit"
                    className="button button-primary"
                    disabled={pending || unchanged}
                  >
                    {pending ? "保存中…" : unchanged ? "変更なし" : editing ? "保存" : "追加"}
                  </button>
                </div>
              </form>
              <ConfirmDialog
                open={remove}
                onOpenChange={(next) => {
                  if (!next && !pending) setRemove(false);
                }}
                title="店舗の別表記を解除しますか？"
                description={editing?.alias_name}
                confirmLabel={pending ? "解除中…" : "解除する"}
                tone="danger"
                confirmDisabled={pending}
                cancelDisabled={pending}
                onConfirm={() => {
                  if (editing) {
                    void change({
                      action: "remove",
                      alias_name: editing.alias_name,
                      expected_display_name: editing.display_name,
                    });
                  }
                }}
              >
                {removeError && <InlineError message={removeError} />}
              </ConfirmDialog>
            </SettingsEditorDialog>
          )}
        </>
      )}
    </section>
  );
}
