import { useId, useRef, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { isValidHouseholdName } from "../../../entities/household";
import { ConfirmDialog } from "../../../shared/ui";
import {
  renameHouseholdMember,
  leaveHousehold,
  removeHouseholdMember,
  renameHousehold,
  transferHouseholdOwner,
} from "../api/household-members";

import styles from "./settings-page.module.css";

export function SettingsMembersSection({
  householdId,
  householdName,
  members,
  viewerId,
  isOwner,
  hidden,
  disabled,
  onRefresh,
  onRenameCommitted,
  onFormClean,
  onPendingChange,
  onLeave,
  onNotice,
}: {
  householdId: string;
  householdName: string;
  members: Household["members"];
  viewerId: string | null;
  isOwner: boolean;
  hidden: boolean;
  disabled: boolean;
  onRefresh: () => Promise<void>;
  onRenameCommitted?: (name: string) => void;
  onFormClean: (formId: string) => void;
  onPendingChange: (pending: boolean) => void;
  onLeave: () => void;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
}) {
  const [pending, setPending] = useState(false);
  const pendingRef = useRef(false);
  const [nameDraft, setNameDraft] = useState(householdName);
  const [prevHouseholdName, setPrevHouseholdName] = useState(householdName);
  const [memberEdit, setMemberEdit] = useState<{ id: string; name: string } | null>(null);
  const [pendingConfirm, setPendingConfirm] = useState<
    | { kind: "remove"; memberId: string }
    | { kind: "leave" }
    | { kind: "transfer"; memberId: string; displayName: string }
    | null
  >(null);

  if (householdName !== prevHouseholdName) {
    setPrevHouseholdName(householdName);
    setNameDraft(householdName);
  }

  const renameHintId = useId();
  const memberHintId = useId();
  const invalidHouseholdName = !!nameDraft.trim() && !isValidHouseholdName(nameDraft);
  const unchangedHouseholdName = nameDraft.trim() === householdName;
  const renameHint = invalidHouseholdName
    ? "家計簿名が長すぎます"
    : !nameDraft.trim()
      ? "家計簿名を入力してください。"
      : "";
  const memberName = memberEdit?.name.trim() ?? "";
  const originalMemberName = members.find((member) => member.id === memberEdit?.id)?.displayName;
  const unchangedMemberName = memberName === originalMemberName;
  const memberHint = !memberName
    ? "表示名を入力してください。"
    : !isValidHouseholdName(memberName)
      ? "表示名が長すぎます。"
      : "";
  const begin = (trackPending = false) => {
    if (disabled || pendingRef.current) return false;
    pendingRef.current = true;
    setPending(true);
    if (trackPending) onPendingChange(true);
    return true;
  };
  const finish = () => {
    pendingRef.current = false;
    setPending(false);
    onPendingChange(false);
  };
  const refresh = async () => {
    try {
      await onRefresh();
    } catch {
      onNotice("変更は保存されました。画面を再読み込みしてください", "warning");
    }
  };

  const handleRename = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = nameDraft.trim();
    if (renameHint || unchangedHouseholdName || !begin(true)) return;
    try {
      const renamed = await renameHousehold({ householdId, name: trimmed });
      setNameDraft(renamed.name);
      onRenameCommitted?.(renamed.name);
      onFormClean("rename-household");
      onNotice("家計簿名を変更しました", "success");
      await refresh();
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "家計簿名を変更できませんでした", "error");
    } finally {
      finish();
    }
  };

  const handleRenameMember = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!memberEdit || memberHint || unchangedMemberName || !begin(true)) return;
    try {
      await renameHouseholdMember({
        householdId,
        memberId: memberEdit.id,
        displayName: memberEdit.name.trim(),
      });
      setMemberEdit(null);
      onFormClean("member-display-name");
      onNotice("表示名を変更しました", "success");
      await refresh();
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "表示名を変更できませんでした", "error");
    } finally {
      finish();
    }
  };

  const handleRemove = async (memberId: string) => {
    if (disabled || pendingRef.current || !begin()) return;
    setPendingConfirm(null);
    try {
      await removeHouseholdMember({ householdId, memberId });
      await onRefresh();
      onNotice("メンバーを除名しました", "success");
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "メンバーを除名できませんでした", "error");
    } finally {
      finish();
    }
  };

  const handleLeave = async () => {
    if (disabled || pendingRef.current || !begin()) return;
    setPendingConfirm(null);
    try {
      await leaveHousehold({ householdId });
      onLeave();
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "家計簿から脱退できませんでした", "error");
    } finally {
      finish();
    }
  };

  const handleTransfer = async (memberId: string, displayName: string) => {
    if (disabled || pendingRef.current || !begin()) return;
    setPendingConfirm(null);
    try {
      await transferHouseholdOwner({ householdId, newOwnerId: memberId });
      await onRefresh();
      onNotice(`${displayName}にオーナーを移譲しました`, "success");
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "オーナーを移譲できませんでした", "error");
    } finally {
      finish();
    }
  };

  return (
    <section className={`panel ${styles.settingsSection}`} hidden={hidden}>
      {isOwner && (
        <div className={styles.householdRenameBlock}>
          <div className={`panel-heading ${styles.panelHeading}`}>
            <h2>家計簿名</h2>
          </div>
          <form
            className={styles.memberActionForm}
            data-unsaved-id="rename-household"
            onSubmit={(event) => void handleRename(event)}
          >
            <label>
              名前
              <input
                value={nameDraft}
                onChange={(event) => setNameDraft(event.currentTarget.value)}
                disabled={disabled || pending}
                aria-invalid={invalidHouseholdName}
                aria-describedby={!pending && renameHint ? renameHintId : undefined}
                required
              />
            </label>
            <div className={styles.memberActionButtons}>
              <button
                type="submit"
                className="button button-soft"
                disabled={disabled || pending || unchangedHouseholdName || Boolean(renameHint)}
                aria-describedby={!pending && renameHint ? renameHintId : undefined}
              >
                {pending ? "保存中…" : unchangedHouseholdName ? "変更なし" : "名前を変更"}
              </button>
              {nameDraft !== householdName && (
                <button
                  type="button"
                  className="button button-outline"
                  disabled={pending}
                  onClick={() => {
                    setNameDraft(householdName);
                    onFormClean("rename-household");
                  }}
                >
                  取消
                </button>
              )}
            </div>
            <small
              id={renameHintId}
              className={invalidHouseholdName ? undefined : styles.actionHint}
            >
              {pending ? "" : renameHint}
            </small>
          </form>
        </div>
      )}
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2>メンバー</h2>
        <span className="count-badge">{members.length}</span>
      </div>
      {members.map((member) => (
        <div className={styles.settingRow} key={member.id}>
          <div className="profile-avatar">{member.displayName.slice(0, 1)}</div>
          <div className={styles.memberIdentity}>
            <b>{member.displayName}</b>
            <small>{member.role === "OWNER" ? "オーナー" : "メンバー"}</small>
            {member.loginLinked === false && <small>ログイン未連携</small>}
          </div>
          <div className={styles.memberActions}>
            {(isOwner || member.id === viewerId) && memberEdit === null && (
              <button
                className="button button-outline"
                type="button"
                aria-label={`${member.displayName}の表示名を変更`}
                disabled={disabled || pending}
                onClick={() => setMemberEdit({ id: member.id, name: member.displayName })}
              >
                表示名を変更
              </button>
            )}
            {member.id === viewerId ? (
              <button
                className="button button-outline"
                type="button"
                disabled={disabled || pending}
                onClick={() => setPendingConfirm({ kind: "leave" })}
              >
                脱退
              </button>
            ) : isOwner ? (
              <>
                {member.loginLinked === true && (
                  <button
                    className="button button-outline"
                    type="button"
                    disabled={disabled || pending}
                    onClick={() =>
                      setPendingConfirm({
                        kind: "transfer",
                        memberId: member.id,
                        displayName: member.displayName,
                      })
                    }
                  >
                    オーナーを移譲
                  </button>
                )}
                <button
                  className="button button-danger-outline"
                  type="button"
                  disabled={disabled || pending}
                  onClick={() => setPendingConfirm({ kind: "remove", memberId: member.id })}
                >
                  除名
                </button>
              </>
            ) : null}
          </div>
          {memberEdit?.id === member.id && (
            <form
              className={styles.memberActionForm}
              data-unsaved-id="member-display-name"
              onSubmit={(event) => void handleRenameMember(event)}
            >
              <label>
                表示名
                <input
                  value={memberEdit.name}
                  onChange={(event) =>
                    setMemberEdit({ id: member.id, name: event.currentTarget.value })
                  }
                  disabled={disabled || pending}
                  aria-describedby={!pending && memberHint ? memberHintId : undefined}
                  required
                />
              </label>
              <button
                type="submit"
                className="button button-primary"
                disabled={disabled || pending || unchangedMemberName || Boolean(memberHint)}
                aria-describedby={!pending && memberHint ? memberHintId : undefined}
              >
                {pending ? "保存中…" : unchangedMemberName ? "変更なし" : "保存"}
              </button>
              <button
                type="button"
                className="button button-outline"
                disabled={pending}
                onClick={() => {
                  setMemberEdit(null);
                  onFormClean("member-display-name");
                }}
              >
                取消
              </button>
              <small id={memberHintId} className={styles.actionHint}>
                {pending ? "" : memberHint}
              </small>
            </form>
          )}
        </div>
      ))}
      <ConfirmDialog
        open={pendingConfirm !== null}
        onOpenChange={(open) => {
          if (!open) setPendingConfirm(null);
        }}
        title={
          pendingConfirm?.kind === "leave"
            ? "家計簿から脱退しますか？"
            : pendingConfirm?.kind === "transfer"
              ? "オーナーを移譲しますか？"
              : "メンバーを除名しますか？"
        }
        description={
          pendingConfirm?.kind === "leave"
            ? "この家計簿から脱退すると、再度招待されるまでアクセスできなくなります。"
            : pendingConfirm?.kind === "transfer"
              ? `${pendingConfirm.displayName}にオーナー権限を移譲します。`
              : "このメンバーを家計簿から除名します。この操作は取り消せません。"
        }
        confirmLabel={
          pendingConfirm?.kind === "leave"
            ? "脱退する"
            : pendingConfirm?.kind === "transfer"
              ? "移譲する"
              : "除名する"
        }
        tone={pendingConfirm?.kind === "transfer" ? "primary" : "danger"}
        confirmDisabled={disabled || pending}
        cancelDisabled={disabled || pending}
        onConfirm={() => {
          if (!pendingConfirm) return;
          if (pendingConfirm.kind === "leave") {
            void handleLeave();
          } else if (pendingConfirm.kind === "transfer") {
            void handleTransfer(pendingConfirm.memberId, pendingConfirm.displayName);
          } else {
            void handleRemove(pendingConfirm.memberId);
          }
        }}
      />
    </section>
  );
}
