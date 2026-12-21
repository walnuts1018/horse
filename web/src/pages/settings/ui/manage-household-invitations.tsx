import { Plus } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import { errorMessage, formatTokyoDateTimeLocal } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  createHouseholdInvitation,
  readHouseholdInvitations,
  revokeHouseholdInvitation,
  type HouseholdInvitation,
} from "../api/household-invitations";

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
  const [issued, setIssued] = useState<{ invitation: HouseholdInvitation; link: string } | null>(
    null,
  );
  const titleId = useId();
  const formTitleId = useId();
  const issuedTitleId = useId();
  const expiryId = useId();
  const [expiresInDays, setExpiresInDays] = useState("7");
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
  const onNoticeRef = useRef(onNotice);
  const invitationsRequestSequence = useRef(0);

  useEffect(() => {
    onNoticeRef.current = onNotice;
  }, [onNotice]);

  const refreshInvitations = useCallback(async () => {
    const requestId = ++invitationsRequestSequence.current;
    setLoadState("loading");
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
    try {
      const page = await readHouseholdInvitations(householdId, invitationsCursor);
      if (invitationsRequestSequence.current !== requestId) return;
      setInvitations((current) => [...current, ...page.invitations]);
      setInvitationsCursor(page.endCursor);
      setInvitationsHasNextPage(page.hasNextPage);
    } catch (reason) {
      if (invitationsRequestSequence.current !== requestId) return;
      onNoticeRef.current(errorMessage(reason), "error");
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
      onInvitationFormSaved();
      setIssued({
        invitation: created.invitation,
        link: `${window.location.origin}/#invite=${encodeURIComponent(created.token)}`,
      });
      void refreshInvitations();
      onNotice("招待を発行しました", "success");
      requestAnimationFrame(() => copyButton.current?.focus());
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

  const copyInvitation = async (link: string) => {
    try {
      await navigator.clipboard.writeText(link);
      onNotice("招待リンクをコピーしました", "success");
    } catch {
      copyInput.current?.focus();
      copyInput.current?.select();
      onNotice("自動でコピーできませんでした。選択したリンクをコピーしてください。", "error");
    }
  };

  return (
    <section
      className={`panel ${styles.settingsSection}`}
      aria-labelledby={titleId}
      hidden={hidden}
    >
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2 id={titleId}>招待</h2>
      </div>
      <form
        className={invitationStyles.issueForm}
        aria-labelledby={formTitleId}
        data-unsaved-id="create-invitation"
        onSubmit={(event) => void issueInvitation(event)}
      >
        <h3 id={formTitleId}>新しい招待リンク</h3>
        {issueError && <InlineError message={issueError} />}
        <div className={styles.memberActionForm}>
          <div className={styles.memberActionField}>
            <label htmlFor={expiryId}>有効期間</label>
            <select
              id={expiryId}
              value={expiresInDays}
              disabled={disabled}
              onChange={(event) => setExpiresInDays(event.target.value)}
            >
              <option value="1">1日</option>
              <option value="7">7日</option>
              <option value="30">30日</option>
            </select>
          </div>
          <button
            ref={issueButton}
            type="submit"
            className="button button-primary"
            disabled={disabled || operation === "issue"}
          >
            {operation !== "issue" && <Plus size={15} aria-hidden="true" />}
            {operation === "issue" ? "発行中…" : "招待リンクを発行"}
          </button>
        </div>
      </form>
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
      {(listedInvitations.length > 0 || invitationsHasNextPage) && (
        <section className={invitationStyles.issuedLinks} aria-labelledby={issuedTitleId}>
          <h3 id={issuedTitleId}>発行済みの招待リンク</h3>
          <ul className={invitationStyles.issuedRows}>
            {listedInvitations.map((invitation) => {
              const pending = invitation.__typename === "PendingHouseholdInvitation";
              const shareable =
                pending && issued?.invitation.id === invitation.id ? issued.link : null;
              return (
                <li className={invitationStyles.issuedEntry} key={invitation.id}>
                  <div className={`${styles.settingRow} ${invitationStyles.issuedSummary}`}>
                    <div className={`pool-avatar ${styles.poolAvatar}`} aria-hidden="true">
                      招
                    </div>
                    <div>
                      <b>
                        <time dateTime={invitation.expiresAt}>
                          {invitationExpiry(invitation.expiresAt)}
                        </time>
                        まで
                      </b>
                      <small>
                        {invitation.__typename === "AcceptedHouseholdInvitation"
                          ? "参加済み"
                          : invitation.__typename === "RevokedHouseholdInvitation"
                            ? "無効"
                            : invitation.__typename === "ExpiredHouseholdInvitation"
                              ? "期限切れ"
                              : "未使用"}
                      </small>
                    </div>
                    {pending && (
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
                    )}
                  </div>
                  {shareable && (
                    <div className={`${styles.invitationIssued} ${invitationStyles.shareableLink}`}>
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
                        disabled={disabled}
                        onClick={() => void copyInvitation(shareable)}
                      >
                        リンクをコピー
                      </button>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
          {invitationsHasNextPage && (
            <button
              className="text-button"
              type="button"
              disabled={invitationsPageLoading}
              onClick={() => void loadMoreInvitations()}
            >
              {invitationsPageLoading ? "読み込み中" : "さらに表示"}
            </button>
          )}
        </section>
      )}
      <ConfirmDialog
        open={!hidden && revokeTarget !== null}
        onOpenChange={(open) => {
          if (!open && operationRef.current !== "revoke") setRevokeTarget(null);
        }}
        title="招待リンクを無効にしますか？"
        description={revokeTarget ? `有効期限: ${invitationExpiry(revokeTarget.expiresAt)}` : ""}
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
