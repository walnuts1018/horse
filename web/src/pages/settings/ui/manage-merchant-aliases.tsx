import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowRight, Plus } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { InlineError } from "../../../shared/ui";
import {
  changeMerchantAliases,
  merchantAliasQueryKey,
  readMerchantAliases,
  type MerchantAlias,
} from "../api/merchant-aliases";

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
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState("");
  const displayNameInput = useRef<HTMLInputElement>(null);
  const running = useRef(false);

  const reset = () => {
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
      setError(reason instanceof Error ? reason.message : "保存できませんでした。");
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

  return (
    <section className={"panel " + styles.settingsSection} hidden={!enabled}>
      <h2>店舗の別表記</h2>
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
          {aliases.data.length > 0 && (
            <ul className={css.aliases} aria-label="登録済みの別表記">
              {aliases.data.map((entry) => (
                <li key={entry.alias_name}>
                  <div className={css.names}>
                    <span>{entry.alias_name}</span>
                    <ArrowRight size={16} aria-label="集計名" />
                    <strong>{entry.display_name}</strong>
                  </div>
                  <div className={css.actions}>
                    <button
                      type="button"
                      className="text-button"
                      aria-label={entry.alias_name + "の集計名を編集"}
                      disabled={pending || editing !== null || Boolean(aliasName || displayName)}
                      onClick={() => {
                        setError("");
                        setNotice("");
                        setEditing(entry);
                        setAliasName(entry.alias_name);
                        setDisplayName(entry.display_name);
                        displayNameInput.current?.focus();
                      }}
                    >
                      編集
                    </button>
                    <button
                      type="button"
                      className="text-button"
                      aria-label={entry.alias_name + "の登録を解除"}
                      disabled={pending}
                      onClick={() =>
                        void change({
                          action: "remove",
                          alias_name: entry.alias_name,
                          expected_display_name: entry.display_name,
                        })
                      }
                    >
                      解除
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
          <form className={css.form} onSubmit={submit} data-unsaved-id="merchant-aliases">
            <label>
              別表記
              <input
                value={aliasName}
                maxLength={200}
                required
                readOnly={editing !== null}
                disabled={pending}
                onChange={(event) => setAliasName(event.target.value)}
              />
            </label>
            <label>
              集計名
              <input
                ref={displayNameInput}
                value={displayName}
                maxLength={200}
                required
                disabled={pending}
                onChange={(event) => setDisplayName(event.target.value)}
              />
            </label>
            <div className={css.actions}>
              <button type="submit" className="button button-primary" disabled={pending}>
                {!editing && !pending && <Plus size={16} aria-hidden="true" />}
                {pending ? "保存中…" : editing ? "保存" : "追加"}
              </button>
              {(editing || aliasName || displayName) && (
                <button
                  type="button"
                  className="button button-soft"
                  disabled={pending}
                  onClick={() => {
                    setError("");
                    reset();
                  }}
                >
                  取り消す
                </button>
              )}
            </div>
            {error && <InlineError message={error} />}
            {notice && <output>{notice}</output>}
          </form>
        </>
      )}
    </section>
  );
}
