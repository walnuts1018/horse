import { Plus } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type SubmitEvent } from "react";

import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui";
import {
  createHouseholdInvitation,
  readHouseholdInvitations,
  revokeHouseholdInvitation,
  type HouseholdInvitation,
} from "../api/household-invitations";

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
  const [invitationLink, setInvitationLink] = useState("");
  const [issuedInvitationId, setIssuedInvitationId] = useState("");
  const [expiresInDays, setExpiresInDays] = useState("7");
  const [revokeTargetId, setRevokeTargetId] = useState<string | null>(null);
  const onNoticeRef = useRef(onNotice);
  const invitationsRequestSequence = useRef(0);
  const pendingInvitationCount = invitations.filter(
    (invitation) => invitation.__typename === "PendingHouseholdInvitation",
  ).length;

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
      setInvitationLink("");
      setIssuedInvitationId("");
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
      setInvitationLink(`${window.location.origin}/#invite=${encodeURIComponent(created.token)}`);
      setIssuedInvitationId(created.invitation.id);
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
      if (invitationId === issuedInvitationId) {
        setInvitationLink("");
        setIssuedInvitationId("");
      }
      await refreshInvitations();
      onNotice("招待を失効しました", "success");
    } catch (reason) {
      onNotice(errorMessage(reason), "error");
    } finally {
      onPendingChange(false);
    }
  };

  return (
    <section className={`panel ${styles.settingsSection}`} hidden={hidden}>
      <div className={`panel-heading ${styles.panelHeading}`}>
        <div>
          <span className="eyebrow">共同編集</span>
          <h2>招待</h2>
        </div>
        <span>
          {"表示中の未使用招待 "}
          {pendingInvitationCount}件
        </span>
      </div>
      <form
        className="inline-create"
        data-unsaved-id="create-invitation"
        onSubmit={(event) => void issueInvitation(event)}
      >
        <label>
          有効期間
          <select value={expiresInDays} onChange={(event) => setExpiresInDays(event.target.value)}>
            <option value="1">1日</option>
            <option value="7">7日</option>
            <option value="30">30日</option>
          </select>
        </label>
        <button type="submit" className="button button-primary" disabled={disabled}>
          <Plus size={15} />
          招待リンクを発行
        </button>
      </form>
      {invitationLink && (
        <div className={styles.invitationIssued}>
          <input aria-label="招待リンク" readOnly value={invitationLink} />
          <button
            type="button"
            className="button button-soft"
            onClick={() =>
              void navigator.clipboard
                .writeText(invitationLink)
                .then(() => onNotice("招待リンクをコピーしました", "success"))
                .catch(() => onNotice("招待リンクをコピーできませんでした", "error"))
            }
          >
            リンクをコピー
          </button>
        </div>
      )}
      <div className={styles.settingsRows}>
        {invitations.map((invitation) => (
          <div className={styles.settingRow} key={invitation.id}>
            <div className={`pool-avatar ${styles.poolAvatar}`}>招</div>
            <div>
              <b>{new Date(invitation.expiresAt).toLocaleDateString("ja-JP")}まで</b>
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
            {invitation.__typename === "PendingHouseholdInvitation" && (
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
        ))}
      </div>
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
