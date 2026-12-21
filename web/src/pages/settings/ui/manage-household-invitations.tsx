import { Dialog } from "@base-ui/react/dialog";
import { Copy, Plus } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import { errorMessage, formatTokyoDateTimeLocal } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  createHouseholdInvitation,
  readHouseholdInvitations,
  revokeHouseholdInvitation,
  type HouseholdInvitation,
} from "../api/household-invitations";
import { SettingsEditorDialog } from "./settings-editor-dialog";

import invitationStyles from "./manage-household-invitations.module.css";
import styles from "./settings-page.module.css";

function invitationExpiry(timestamp: string) {
  return formatTokyoDateTimeLocal(timestamp).replaceAll("-", "/").replace("T", " ");
}

export function ManageHouseholdInvitations({
  householdId,
  hidden,
  disabled,
  onNotice,
  onPendingChange,
  onInvitationFormSaved,
}: {
  householdId: string;
  hidden: boolean;
  disabled: boolean;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onPendingChange: (pending: boolean) => void;
  onInvitationFormSaved: () => void;
}) {
  const [invitations, setInvitations] = useState<HouseholdInvitation[]>([]);
  const [invitationsCursor, setInvitationsCursor] = useState<string | null>(null);
  const [invitationsHasNextPage, setInvitationsHasNextPage] = useState(false);
  const [invitationsPageLoading, setInvitationsPageLoading] = useState(false);
  const [pageError, setPageError] = useState("");
  const [issued, setIssued] = useState<{ invitation: HouseholdInvitation; link: string } | null>(
    null,
  );
  const [issueOpen, setIssueOpen] = useState(false);
  const expiryInput = useRef<HTMLSelectElement>(null);
  const issueSucceeded = useRef(false);
  const closeIssue = () => {
    setIssueOpen(false);
    setIssueError("");
    setExpiresInDays("7");
    onInvitationFormSaved();
  };
  const titleId = useId();
  const issuedTitleId = useId();
  const expiryId = useId();
  const [expiresInDays, setExpiresInDays] = useState("7");
  const [checkedAt, setCheckedAt] = useState(0);
  const [copyFailed, setCopyFailed] = useState(false);
  const [revokeTarget, setRevokeTarget] = useState<HouseholdInvitation | null>(null);
  const [loadState, setLoadState] = useState<"loading" | "ready" | { error: string }>("loading");
  const [issueError, setIssueError] = useState("");
  const [revokeError, setRevokeError] = useState("");
  const [operation, setOperation] = useState<"issue" | "revoke" | null>(null);
  const operationRef = useRef<"issue" | "revoke" | null>(null);
  const copyInput = useRef<HTMLInputElement>(null);
  const copyButton = useRef<HTMLButtonElement>(null);
  const revokeButton = useRef<HTMLButtonElement>(null);
  const issueButton = useRef<HTMLButtonElement>(null);
  const finishOperation = () => {
    operationRef.current = null;
    setOperation(null);
    onPendingChange(false);
  };
  const invitationsRequestSequence = useRef(0);

  const refreshInvitations = useCallback(async () => {
    const requestId = ++invitationsRequestSequence.current;
    setLoadState("loading");
    setPageError("");
    try {
      const page = await readHouseholdInvitations(householdId);
      if (invitationsRequestSequence.current !== requestId) return;
      setInvitations(page.invitations);
      setInvitationsCursor(page.endCursor);
      setInvitationsHasNextPage(page.hasNextPage);
      setLoadState("ready");
    } catch (reason) {
      if (invitationsRequestSequence.current !== requestId) return;
      setLoadState({ error: errorMessage(reason) });
    }
  }, [householdId]);

  const loadMoreInvitations = async () => {
    if (!invitationsCursor || invitationsPageLoading) return;
    const requestId = invitationsRequestSequence.current;
    setInvitationsPageLoading(true);
    setPageError("");
    try {
      const page = await readHouseholdInvitations(householdId, invitationsCursor);
      if (invitationsRequestSequence.current !== requestId) return;
      setInvitations((current) => [...current, ...page.invitations]);
      setInvitationsCursor(page.endCursor);
      setInvitationsHasNextPage(page.hasNextPage);
    } catch (reason) {
      if (invitationsRequestSequence.current !== requestId) return;
      setPageError(errorMessage(reason));
    } finally {
      setInvitationsPageLoading(false);
    }
  };

  useEffect(() => {
    if (hidden) return;
    queueMicrotask(() => {
      void refreshInvitations();
    });
  }, [hidden, refreshInvitations]);

  const issueInvitation = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (disabled || operationRef.current) return;
    operationRef.current = "issue";
    setOperation("issue");
    setIssueError("");
    onPendingChange(true);
    try {
      const expiresAt = new Date(Date.now() + Number(expiresInDays) * 86_400_000).toISOString();
      const created = await createHouseholdInvitation({ householdId, expiresAt });
      issueSucceeded.current = true;
      closeIssue();
      setCopyFailed(false);
      setIssued({
        invitation: created.invitation,
        link: `${window.location.origin}/#invite=${encodeURIComponent(created.token)}`,
      });
      void refreshInvitations();
      onNotice("招待を発行しました", "success");
    } catch (reason) {
      setIssueError(errorMessage(reason));
    } finally {
      finishOperation();
    }
  };

  const revokeInvitation = async (invitationId: string) => {
    if (disabled || operationRef.current) return;
    operationRef.current = "revoke";
    setOperation("revoke");
    setRevokeError("");
    onPendingChange(true);
    try {
      await revokeHouseholdInvitation({ householdId, invitationId });
      setIssued((current) => (current?.invitation.id === invitationId ? null : current));
      setInvitations((current) =>
        current.map((record) =>
          record.id === invitationId
            ? { ...record, __typename: "RevokedHouseholdInvitation" }
            : record,
        ),
      );
      setRevokeTarget(null);
      void refreshInvitations();
      onNotice("招待リンクを無効にしました", "success");
    } catch (reason) {
      setRevokeError(errorMessage(reason));
    } finally {
      finishOperation();
    }
  };

  const listedInvitations =
    issued && !invitations.some(({ id }) => id === issued.invitation.id)
      ? [issued.invitation, ...invitations]
      : invitations;

  const activeInvitations: HouseholdInvitation[] = [];
  const pastInvitations: HouseholdInvitation[] = [];
  for (const invitation of listedInvitations) {
    if (invitation.__typename !== "PendingHouseholdInvitation") {
      pastInvitations.push(invitation);
    } else if (Date.parse(invitation.expiresAt) <= checkedAt) {
      pastInvitations.push({ ...invitation, __typename: "ExpiredHouseholdInvitation" });
    } else {
      activeInvitations.push(invitation);
    }
  }
  const nextExpiry = activeInvitations.reduce(
    (soonest, invitation) => Math.min(soonest, Date.parse(invitation.expiresAt)),
    Infinity,
  );

  useEffect(() => {
    if (hidden || !Number.isFinite(nextExpiry)) return;
    const remaining = Math.max(0, nextExpiry - Math.max(Date.now(), checkedAt));
    const timer = window.setTimeout(
      () => setCheckedAt(Date.now()),
      Math.min(remaining + 1, 2 ** 31 - 1),
    );
    return () => window.clearTimeout(timer);
  }, [checkedAt, hidden, nextExpiry]);

  const copyInvitation = async (link: string) => {
    setCopyFailed(false);
    try {
      await navigator.clipboard.writeText(link);
      onNotice("招待リンクをコピーしました", "success");
    } catch {
      copyInput.current?.focus();
      copyInput.current?.select();
      setCopyFailed(true);
    }
  };

  return (
    <section
      className={`panel ${styles.settingsSection}`}
      aria-labelledby={titleId}
      hidden={hidden}
    >
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2 id={titleId}>招待リンク</h2>
        <button
          ref={issueButton}
          type="button"
          className="button button-soft"
          disabled={disabled}
          onClick={() => {
            issueSucceeded.current = false;
            setIssueOpen(true);
          }}
        >
          <Plus size={16} aria-hidden="true" />
          新規発行
        </button>
      </div>
      {issueOpen && !hidden && (
        <SettingsEditorDialog
          title="新しい招待リンク"
          initialFocus={expiryInput}
          finalFocus={() =>
            issueSucceeded.current
              ? (copyButton.current ?? issueButton.current)
              : issueButton.current
          }
          pending={operation === "issue"}
          onDismiss={closeIssue}
        >
          <form
            className={styles.settingsEditor}
            aria-label="新しい招待リンク"
            data-unsaved-id="create-invitation"
            onSubmit={(event) => void issueInvitation(event)}
          >
            <label htmlFor={expiryId}>
              有効期間
              <select
                ref={expiryInput}
                id={expiryId}
                value={expiresInDays}
                disabled={disabled}
                onChange={(event) => setExpiresInDays(event.target.value)}
              >
                <option value="1">1日</option>
                <option value="7">7日</option>
                <option value="30">30日</option>
              </select>
            </label>
            {issueError && <InlineError message={issueError} />}
            <div className={styles.settingsEditorActions}>
              <Dialog.Close type="button" className="button button-soft" disabled={disabled}>
                キャンセル
              </Dialog.Close>
              <button type="submit" className="button button-primary" disabled={disabled}>
                {operation === "issue" ? "発行中…" : "招待リンクを発行"}
              </button>
            </div>
          </form>
        </SettingsEditorDialog>
      )}
      {loadState === "loading" && listedInvitations.length === 0 && (
        <output className={invitationStyles.invitationLoading}>招待リンクを読み込み中…</output>
      )}
      {typeof loadState === "object" && (
        <div className={styles.dataActions}>
          <InlineError message={loadState.error} />
          <button
            type="button"
            className="button button-soft"
            onClick={() => void refreshInvitations()}
          >
            招待一覧を再読み込み
          </button>
        </div>
      )}
      {activeInvitations.length > 0 ? (
        <section aria-labelledby={issuedTitleId} className={invitationStyles.issuedLinks}>
          <h3 id={issuedTitleId}>使える招待リンク</h3>
          <ul className={invitationStyles.issuedRows}>
            {activeInvitations.map((invitation) => {
              const shareable = issued?.invitation.id === invitation.id ? issued.link : null;
              return (
                <li className={invitationStyles.issuedEntry} key={invitation.id}>
                  <div className={invitationStyles.issuedSummary}>
                    <div>
                      <span>有効期限</span>
                      <time dateTime={invitation.expiresAt}>
                        {invitationExpiry(invitation.expiresAt)}
                      </time>
                      <small className={invitationStyles.issuedDate}>
                        発行 {invitationExpiry(invitation.createdAt)}
                      </small>
                    </div>
                    <button
                      type="button"
                      className="text-button"
                      disabled={disabled}
                      onClick={(event) => {
                        revokeButton.current = event.currentTarget;
                        setRevokeError("");
                        setRevokeTarget(invitation);
                      }}
                    >
                      無効にする
                    </button>
                  </div>
                  {shareable && (
                    <div className={invitationStyles.shareableLink}>
                      <input
                        ref={copyInput}
                        aria-label="招待リンク"
                        readOnly
                        value={shareable}
                        onFocus={(event) => event.currentTarget.select()}
                      />
                      <button
                        ref={copyButton}
                        type="button"
                        className="button button-soft"
                        aria-label="リンクをコピー"
                        disabled={disabled}
                        onClick={() => void copyInvitation(shareable)}
                      >
                        <Copy size={16} aria-hidden="true" />
                        コピー
                      </button>
                      {copyFailed && (
                        <p className={invitationStyles.copyHint} role="alert">
                          自動でコピーできませんでした。招待リンクを選択したので、手動でコピーしてください。
                        </p>
                      )}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      ) : loadState === "ready" && !invitationsHasNextPage ? (
        <p className={styles.settingsEmpty}>使える招待リンクはありません</p>
      ) : null}
      {pastInvitations.length > 0 && (
        <details className={styles.settingsHistory}>
          <summary>招待の履歴</summary>
          <ul className={invitationStyles.issuedRows}>
            {pastInvitations.map((invitation) => (
              <li className={invitationStyles.issuedEntry} key={invitation.id}>
                <div className={invitationStyles.issuedSummary}>
                  <div>
                    <span>有効期限</span>
                    <time dateTime={invitation.expiresAt}>
                      {invitationExpiry(invitation.expiresAt)}
                    </time>
                  </div>
                  <span>
                    {invitation.__typename === "AcceptedHouseholdInvitation"
                      ? "参加済み"
                      : invitation.__typename === "RevokedHouseholdInvitation"
                        ? "無効"
                        : "期限切れ"}
                  </span>
                </div>
              </li>
            ))}
          </ul>
        </details>
      )}
      {pageError && <InlineError message={pageError} />}
      {invitationsHasNextPage && (
        <button
          className="text-button"
          type="button"
          disabled={invitationsPageLoading}
          onClick={() => void loadMoreInvitations()}
        >
          {invitationsPageLoading ? "読み込み中…" : pageError ? "続きを読み込み直す" : "さらに表示"}
        </button>
      )}
      <ConfirmDialog
        open={!hidden && revokeTarget !== null}
        onOpenChange={(open) => {
          if (!open && operationRef.current !== "revoke") setRevokeTarget(null);
        }}
        title="招待リンクを無効にしますか？"
        description={
          revokeTarget
            ? `${invitationExpiry(revokeTarget.createdAt)}に発行したリンクは、共有済みの場合も使えなくなります。`
            : ""
        }
        confirmLabel={operation === "revoke" ? "無効化中…" : "無効にする"}
        tone="danger"
        confirmDisabled={disabled || operation === "revoke"}
        cancelDisabled={disabled || operation === "revoke"}
        finalFocus={() =>
          revokeButton.current?.isConnected ? revokeButton.current : issueButton.current
        }
        onConfirm={() => {
          if (revokeTarget) void revokeInvitation(revokeTarget.id);
        }}
      >
        {revokeError && <InlineError message={revokeError} />}
      </ConfirmDialog>
    </section>
  );
}
