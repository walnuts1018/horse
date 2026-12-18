import { AlertDialog } from "@base-ui/react/alert-dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { useEffect, useRef, useState, type SubmitEvent } from "react";

import { errorMessage } from "../../../shared/lib";
import { readMcpAccountLink } from "../api/mcp-account-link";
import {
  readMcpClientCandidates,
  readMcpGrants,
  revokeMcpGrant,
  setMcpGrant,
  type McpClientCandidate,
  type McpGrant,
  type McpGrantInput,
} from "../api/mcp-grants";
import { McpAccountLink } from "./mcp-account-link";

import styles from "./manage-mcp-grants.module.css";
import panel from "./settings-page.module.css";

const scopeLabels = [
  ["READ", "家計簿の読み取り"],
  ["WRITE_PENDING", "未確認の会計の登録・編集"],
  ["WRITE_DOCUMENT", "証憑の登録"],
] as const;

const availableScopes = scopeLabels.filter(([scope]) => scope === "READ");
type Scope = (typeof availableScopes)[number][0];
type GrantDraft = { clientId: string; scopes: readonly Scope[]; grantId?: string };

const newDraft = (): GrantDraft => ({ clientId: "", scopes: ["READ"] });

const seenAt = new Intl.DateTimeFormat("ja-JP", {
  month: "numeric",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

const shortClientId = (clientId: string) =>
  clientId.length > 18 ? `${clientId.slice(0, 8)}…${clientId.slice(-6)}` : clientId;

export function ManageMcpGrants({
  householdId,
  viewerId,
  linkFailed,
  setSettingsPending,
  markFormClean,
}: {
  householdId: string;
  viewerId: string;
  linkFailed: boolean;
  setSettingsPending: (operation: string, pending: boolean) => void;
  markFormClean: (form: string) => void;
}) {
  const queryClient = useQueryClient();
  const account = useQuery({
    queryKey: ["mcp-account-link", viewerId],
    queryFn: ({ signal }) => readMcpAccountLink(signal),
    gcTime: 0,
  });
  const queryKey = ["mcp-grants", householdId, viewerId] as const;
  const query = useQuery({
    queryKey,
    queryFn: () => readMcpGrants(householdId),
    enabled: account.data === true,
    gcTime: 0,
  });
  const candidatesQuery = useQuery({
    queryKey: ["mcp-client-candidates", householdId, viewerId],
    queryFn: () => readMcpClientCandidates(householdId),
    enabled: account.data === true && query.data != null,
    gcTime: 0,
  });
  const [draft, setDraft] = useState<GrantDraft>(newDraft);
  const [approvalTarget, setApprovalTarget] = useState<McpClientCandidate | null>(null);
  const [revokeTarget, setRevokeTarget] = useState<McpGrant | null>(null);
  const [pending, setPending] = useState<"save" | "revoke" | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const inFlight = useRef(false);
  const cancelRevokeRef = useRef<HTMLButtonElement>(null);
  const cancelApprovalRef = useRef<HTMLButtonElement>(null);
  const approvalActionRef = useRef<HTMLButtonElement>(null);
  const editorRef = useRef<HTMLInputElement>(null);
  const feedbackRef = useRef<HTMLOutputElement>(null);
  const revokeConfirmed = useRef(false);
  const approvalConfirmed = useRef(false);

  useEffect(() => {
    return () => {
      markFormClean("mcp-grant");
      setSettingsPending("mcp-grant", false);
    };
  }, [markFormClean, setSettingsPending]);

  useEffect(() => {
    if (draft.grantId) editorRef.current?.focus();
  }, [draft.grantId]);

  if (account.data === null || (account.data === undefined && !account.isError)) return null;
  const grants = query.data ?? [];
  const ownGrantedClients = new Set(
    grants
      .filter(({ ownerMemberId }) => ownerMemberId === viewerId)
      .map(({ clientId }) => clientId),
  );
  const candidates = (candidatesQuery.data ?? []).filter(
    ({ clientId }) => !ownGrantedClients.has(clientId),
  );
  const availableApproval = candidates.some(
    ({ clientId }) => clientId === approvalTarget?.clientId,
  );

  const showEditor = (next: GrantDraft) => {
    setDraft(next);
    markFormClean("mcp-grant");
    setError("");
    setStatus("");
  };

  const updateGrants = (update: (current: readonly McpGrant[]) => readonly McpGrant[]) => {
    queryClient.setQueryData<readonly McpGrant[] | null>(queryKey, (current) =>
      current ? update(current) : current,
    );
  };

  const save = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!draft.grantId || draft.scopes.length === 0) return;
    await saveGrant(draft.clientId, draft.scopes, true);
  };

  const saveGrant = async (clientId: string, scopes: readonly Scope[], editing: boolean) => {
    if (inFlight.current || query.data == null || !clientId) return;
    inFlight.current = true;
    setSettingsPending("mcp-grant", true);
    setPending("save");
    setStatus("");
    setError("");
    try {
      await queryClient.cancelQueries({ queryKey });
      const input: McpGrantInput = { householdId, clientId, scopes };
      const saved = await setMcpGrant(input);
      updateGrants((current) => {
        if (!current.some((grant) => grant.id === saved.id)) return [saved, ...current];
        return current.map((grant) => (grant.id === saved.id ? saved : grant));
      });
      if (editing) {
        setDraft(newDraft());
        markFormClean("mcp-grant");
      } else {
        approvalConfirmed.current = true;
        setApprovalTarget(null);
      }
      setStatus(editing ? "許可を更新しました。" : "読み取りを許可しました。");
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      inFlight.current = false;
      setSettingsPending("mcp-grant", false);
      setPending(null);
    }
  };

  const revoke = async () => {
    if (!revokeTarget || inFlight.current) return;
    inFlight.current = true;
    setSettingsPending("mcp-grant", true);
    revokeConfirmed.current = true;
    const { id } = revokeTarget;
    setRevokeTarget(null);
    setPending("revoke");
    setStatus("");
    setError("");
    try {
      await queryClient.cancelQueries({ queryKey });
      await revokeMcpGrant({ householdId, grantId: id });
      updateGrants((current) => current.filter((grant) => grant.id !== id));
      if (draft.grantId === id) {
        setDraft(newDraft());
        markFormClean("mcp-grant");
      }
      setStatus("許可を取り消しました。");
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      inFlight.current = false;
      setSettingsPending("mcp-grant", false);
      setPending(null);
    }
  };

  return (
    <section className={`panel ${panel.settingsSection} ${styles.section}`}>
      <div className={`panel-heading ${panel.panelHeading}`}>
        <div>
          <h2>AIアプリ連携</h2>
        </div>
      </div>
      {account.data === undefined ? (
        <div className={styles.actions}>
          <p>アカウントの連携状況を読み込めませんでした。</p>
          <button
            type="button"
            className="button"
            disabled={account.isFetching}
            onClick={() => void account.refetch()}
          >
            再読み込み
          </button>
        </div>
      ) : (
        <McpAccountLink
          householdId={householdId}
          viewerId={viewerId}
          linked={account.data}
          linkFailed={linkFailed}
        />
      )}
      {account.data !== true ? null : query.isPending ? (
        <output className={styles.feedback}>読み込み中…</output>
      ) : query.data == null ? (
        <div className={styles.actions}>
          <p>許可の一覧を読み込めませんでした。</p>
          <button
            type="button"
            className="button"
            disabled={query.isFetching}
            onClick={() => void query.refetch()}
          >
            再読み込み
          </button>
        </div>
      ) : (
        <>
          {grants.length === 0 ? (
            <p className={styles.empty}>許可したアプリはありません。</p>
          ) : (
            <ul className={styles.list}>
              {grants.map((grant) => (
                <li key={grant.id}>
                  <div className={styles.grant}>
                    <span>クライアントID</span>
                    <code>{grant.clientId}</code>
                    <span>
                      {scopeLabels
                        .filter(([scope]) => grant.scopes.includes(scope))
                        .map(([, label]) => label)
                        .join("・")}
                    </span>
                  </div>
                  <div className={styles.actions}>
                    {grant.ownerMemberId === viewerId &&
                      grant.scopes.every((scope) => scope === "READ") && (
                        <button
                          type="button"
                          className="button"
                          disabled={pending !== null}
                          onClick={() =>
                            showEditor({
                              grantId: grant.id,
                              clientId: grant.clientId,
                              scopes: availableScopes
                                .map(([scope]) => scope)
                                .filter((scope) => grant.scopes.includes(scope)),
                            })
                          }
                        >
                          変更
                        </button>
                      )}
                    <button
                      type="button"
                      className="button"
                      disabled={pending !== null}
                      onClick={() => {
                        revokeConfirmed.current = false;
                        setRevokeTarget(grant);
                      }}
                    >
                      取り消す
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
          <section className={styles.candidates} aria-label="接続したアプリ">
            <div className={styles.candidateHeading}>
              <h3>接続したアプリ</h3>
              <button
                type="button"
                className="button"
                disabled={candidatesQuery.isFetching || pending !== null}
                onClick={() => void candidatesQuery.refetch()}
              >
                <RefreshCw size={16} aria-hidden="true" /> 更新
              </button>
            </div>
            {candidates.length > 0 ? (
              <ul className={styles.list} aria-busy={candidatesQuery.isFetching}>
                {candidates.map((candidate) => (
                  <li className={styles.candidateRow} key={candidate.clientId}>
                    <div className={styles.grant}>
                      <code dir="ltr">{shortClientId(candidate.clientId)}</code>
                      <time dateTime={candidate.lastSeenAt}>
                        {seenAt.format(new Date(candidate.lastSeenAt))}
                      </time>
                    </div>
                    <div className={styles.actions}>
                      <button
                        type="button"
                        className="button"
                        aria-label={`許可する ${shortClientId(candidate.clientId)}`}
                        disabled={pending !== null}
                        onClick={(event) => {
                          approvalConfirmed.current = false;
                          approvalActionRef.current = event.currentTarget;
                          setError("");
                          setStatus("");
                          setApprovalTarget(candidate);
                        }}
                      >
                        許可する
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            ) : (
              <output className={styles.candidateState}>
                {candidatesQuery.isPending && !candidatesQuery.isError
                  ? "読み込み中…"
                  : candidatesQuery.isError || candidatesQuery.data === null
                    ? "接続したアプリを取得できませんでした。"
                    : "AIアプリから接続すると表示されます。"}
              </output>
            )}
          </section>
          {draft.grantId && (
            <form
              className={styles.form}
              data-unsaved-id="mcp-grant"
              onSubmit={(event) => void save(event)}
            >
              <h3>許可の変更</h3>
              <label className={styles.clientField}>
                クライアントID
                <input
                  ref={editorRef}
                  value={draft.clientId}
                  readOnly
                  disabled={pending !== null}
                  autoCapitalize="none"
                  autoComplete="off"
                  spellCheck={false}
                  maxLength={512}
                />
              </label>
              <fieldset disabled={pending !== null} className={styles.scopes}>
                <legend>許可する操作</legend>
                {availableScopes.map(([scope, label]) => (
                  <label key={scope}>
                    <input
                      type="checkbox"
                      checked={draft.scopes.includes(scope)}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          scopes: event.currentTarget.checked
                            ? [...draft.scopes, scope]
                            : draft.scopes.filter((value) => value !== scope),
                        })
                      }
                    />
                    {label}
                  </label>
                ))}
              </fieldset>
              <div className={styles.actions}>
                <button
                  type="submit"
                  className="button button-primary"
                  disabled={pending !== null || !draft.clientId.trim() || draft.scopes.length === 0}
                >
                  変更を保存
                </button>
                {draft.grantId && (
                  <button
                    type="button"
                    className="button"
                    disabled={pending !== null}
                    onClick={() => showEditor(newDraft())}
                  >
                    編集をやめる
                  </button>
                )}
              </div>
            </form>
          )}
          <output
            ref={feedbackRef}
            tabIndex={-1}
            className={styles.feedback}
            data-error={error ? "" : undefined}
          >
            {pending ? "処理中…" : error || status}
          </output>
        </>
      )}
      <AlertDialog.Root
        open={approvalTarget !== null}
        onOpenChange={(open) => {
          if (!open && pending !== "save") setApprovalTarget(null);
        }}
      >
        <AlertDialog.Portal>
          <AlertDialog.Backdrop className={styles.backdrop} />
          <AlertDialog.Popup
            className={`panel ${styles.dialog}`}
            initialFocus={cancelApprovalRef}
            finalFocus={() =>
              approvalConfirmed.current ? feedbackRef.current : approvalActionRef.current
            }
          >
            <AlertDialog.Title>家計簿の読み取りを許可しますか？</AlertDialog.Title>
            <AlertDialog.Description>
              <code dir="ltr">{approvalTarget?.clientId}</code>
            </AlertDialog.Description>
            {(!availableApproval || error) && (
              <p role="alert">
                {error || "接続候補が見つかりません。AIアプリからもう一度接続してください。"}
              </p>
            )}
            <div className={styles.actions}>
              <AlertDialog.Close
                ref={cancelApprovalRef}
                type="button"
                className="button"
                disabled={pending !== null}
              >
                戻る
              </AlertDialog.Close>
              <button
                type="button"
                className="button button-primary"
                disabled={pending !== null || !availableApproval}
                onClick={() => {
                  if (approvalTarget && availableApproval)
                    void saveGrant(approvalTarget.clientId, ["READ"], false);
                }}
              >
                読み取りを許可
              </button>
            </div>
          </AlertDialog.Popup>
        </AlertDialog.Portal>
      </AlertDialog.Root>
      <AlertDialog.Root
        open={revokeTarget !== null}
        onOpenChange={(open) => {
          if (!open) setRevokeTarget(null);
        }}
      >
        <AlertDialog.Portal>
          <AlertDialog.Backdrop className={styles.backdrop} />
          <AlertDialog.Popup
            className={`panel ${styles.dialog}`}
            initialFocus={cancelRevokeRef}
            finalFocus={() => (revokeConfirmed.current ? feedbackRef.current : null)}
          >
            <AlertDialog.Title>アプリ連携の許可を取り消しますか？</AlertDialog.Title>
            <AlertDialog.Description>
              <code>{revokeTarget?.clientId}</code>
              はこの家計簿にアクセスできなくなります。
            </AlertDialog.Description>
            <div className={styles.actions}>
              <AlertDialog.Close ref={cancelRevokeRef} type="button" className="button">
                戻る
              </AlertDialog.Close>
              <button type="button" className="button button-primary" onClick={() => void revoke()}>
                許可を取り消す
              </button>
            </div>
          </AlertDialog.Popup>
        </AlertDialog.Portal>
      </AlertDialog.Root>
    </section>
  );
}
