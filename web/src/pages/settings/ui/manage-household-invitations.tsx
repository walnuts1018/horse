import { Plus } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui";
import {
  createHouseholdInvitation,
  readHouseholdInvitations,
  revokeHouseholdInvitation,
  type HouseholdInvitation,
} from "../api/household-invitations";

import invitationStyles from "./manage-household-invitations.module.css";
import styles from "./settings-page.module.css";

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
  const [revokeTargetId, setRevokeTargetId] = useState<string | null>(null);
  const onNoticeRef = useRef(onNotice);
  const invitationsRequestSequence = useRef(0);

  useEffect(() => {
    onNoticeRef.current = onNotice;
  }, [onNotice]);

  const refreshInvitations = useCallback(async () => {
    const requestId = ++invitationsRequestSequence.current;
    const page = await readHouseholdInvitations(householdId);
    if (invitationsRequestSequence.current !== requestId) return;
    setInvitations(page.invitations);
    setInvitationsCursor(page.endCursor);
    setInvitationsHasNextPage(page.hasNextPage);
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
      setIssued(null);
      void refreshInvitations().catch((reason) =>
        onNoticeRef.current(errorMessage(reason), "error"),
      );
    });
  }, [hidden, refreshInvitations]);

  const issueInvitation = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    onPendingChange(true);
    try {
      const expiresAt = new Date(Date.now() + Number(expiresInDays) * 86_400_000).toISOString();
      const created = await createHouseholdInvitation({ householdId, expiresAt });
      onInvitationFormSaved();
      setIssued({
        invitation: created.invitation,
        link: `${window.location.origin}/#invite=${encodeURIComponent(created.token)}`,
      });
      await refreshInvitations();
      onNotice("招待を発行しました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      onPendingChange(false);
    }
  };

  const revokeInvitation = async (invitationId: string) => {
    setRevokeTargetId(null);
    onPendingChange(true);
    try {
      await revokeHouseholdInvitation({ householdId, invitationId });
      setIssued((current) => (current?.invitation.id === invitationId ? null : current));
      await refreshInvitations();
      onNotice("招待を失効しました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      onPendingChange(false);
    }
  };

  const listedInvitations =
    issued && !invitations.some(({ id }) => id === issued.invitation.id)
      ? [issued.invitation, ...invitations]
      : invitations;

  const copyInvitation = (link: string) => {
    void navigator.clipboard
      .writeText(link)
      .then(() => onNotice("招待リンクをコピーしました", "success"))
      .catch(() => onNotice("招待リンクをコピーできませんでした", "error"));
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
          <button type="submit" className="button button-primary" disabled={disabled}>
            <Plus size={15} aria-hidden="true" />
            招待リンクを発行
          </button>
        </div>
      </form>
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
                          {new Date(invitation.expiresAt).toLocaleDateString("ja-JP")}
                        </time>
                        まで
                      </b>
                      <small>
                        {invitation.__typename === "AcceptedHouseholdInvitation"
                          ? "参加済み"
                          : invitation.__typename === "RevokedHouseholdInvitation"
                            ? "失効"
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
                        onClick={() => setRevokeTargetId(invitation.id)}
                      >
                        失効
                      </button>
                    )}
                  </div>
                  {shareable && (
                    <div className={`${styles.invitationIssued} ${invitationStyles.shareableLink}`}>
                      <input aria-label="招待リンク" readOnly value={shareable} />
                      <button
                        type="button"
                        className="button button-soft"
                        disabled={disabled}
                        onClick={() => copyInvitation(shareable)}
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
        open={revokeTargetId !== null}
        onOpenChange={(open) => {
          if (!open) setRevokeTargetId(null);
        }}
        title="招待を失効しますか？"
        description="この招待リンクは無効になり、使用できなくなります。"
        confirmLabel="失効する"
        tone="danger"
        confirmDisabled={disabled}
        cancelDisabled={disabled}
        onConfirm={() => {
          if (revokeTargetId) void revokeInvitation(revokeTargetId);
        }}
      />
    </section>
  );
}
