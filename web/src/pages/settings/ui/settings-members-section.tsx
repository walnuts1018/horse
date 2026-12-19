import { Plus } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { isValidHouseholdName } from "../../../entities/household";
import { ConfirmDialog } from "../../../shared/ui";
import {
  addHouseholdMember,
  deleteHousehold,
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
  const [newMemberName, setNewMemberName] = useState("");
  const [pendingConfirm, setPendingConfirm] = useState<
    | { kind: "remove"; memberId: string }
    | { kind: "leave" }
    | { kind: "delete" }
    | { kind: "transfer"; memberId: string; displayName: string }
    | null
  >(null);

  if (householdName !== prevHouseholdName) {
    setPrevHouseholdName(householdName);
    setNameDraft(householdName);
  }

  const invalidHouseholdName = !!nameDraft.trim() && !isValidHouseholdName(nameDraft);
  const invalidMemberName = !!newMemberName.trim() && !isValidHouseholdName(newMemberName);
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
    if (!isValidHouseholdName(trimmed) || trimmed === householdName || !begin(true)) return;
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

  const handleAddMember = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = newMemberName.trim();
    if (!isValidHouseholdName(trimmed) || !begin(true)) return;
    try {
      const added = await addHouseholdMember({ householdId, displayName: trimmed });
      setNewMemberName("");
      onFormClean("add-household-member");
      onNotice(`${added.displayName}を追加しました`, "success");
      await refresh();
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "メンバーを追加できませんでした", "error");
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

  const handleDelete = async () => {
    if (disabled || pendingRef.current || !begin()) return;
    setPendingConfirm(null);
    try {
      await deleteHousehold({ householdId });
      onLeave();
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "家計簿を削除できませんでした", "error");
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
                aria-describedby={
                  invalidHouseholdName ? "settings-household-name-error" : undefined
                }
                required
              />
            </label>
            <div className={styles.memberActionButtons}>
              <button
                type="submit"
                className="button button-soft"
                disabled={
                  disabled ||
                  pending ||
                  !isValidHouseholdName(nameDraft) ||
                  nameDraft.trim() === householdName
                }
              >
                名前を変更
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
            {invalidHouseholdName && (
              <small id="settings-household-name-error">家計簿名が長すぎます</small>
            )}
          </form>
        </div>
      )}
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2>メンバー</h2>
        <span className="count-badge">{members.length}</span>
      </div>
      {isOwner && (
        <form
          className={styles.memberActionForm}
          data-unsaved-id="add-household-member"
          onSubmit={(event) => void handleAddMember(event)}
        >
          <label>
            新しいメンバー名
            <input
              value={newMemberName}
              onChange={(event) => setNewMemberName(event.currentTarget.value)}
              placeholder="例: パートナー"
              disabled={disabled || pending}
              aria-invalid={invalidMemberName}
              aria-describedby={invalidMemberName ? "settings-member-name-error" : undefined}
              required
            />
          </label>
          <button
            type="submit"
            className="button button-primary"
            disabled={disabled || pending || !isValidHouseholdName(newMemberName)}
          >
            <Plus size={16} aria-hidden="true" />
            メンバーを追加
          </button>
          {invalidMemberName && (
            <small id="settings-member-name-error">メンバー名が長すぎます</small>
          )}
        </form>
      )}
      {members.map((member) => (
        <div className={styles.settingRow} key={member.id}>
          <div className="profile-avatar">{member.displayName.slice(0, 1)}</div>
          <div className={styles.memberIdentity}>
            <b>{member.displayName}</b>
            <small>{member.role === "OWNER" ? "オーナー" : "メンバー"}</small>
          </div>
          <div className={styles.memberActions}>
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
        </div>
      ))}
      {isOwner && (
        <div className={styles.dangerZone}>
          <div>
            <b>家計簿を削除</b>
            <small>購入履歴やメンバーを含むすべてのデータが削除されます。</small>
          </div>
          <button
            className="button button-danger-outline"
            type="button"
            disabled={disabled || pending}
            onClick={() => setPendingConfirm({ kind: "delete" })}
          >
            家計簿を削除
          </button>
        </div>
      )}
      <ConfirmDialog
        open={pendingConfirm !== null}
        onOpenChange={(open) => {
          if (!open) setPendingConfirm(null);
        }}
        title={
          pendingConfirm?.kind === "leave"
            ? "家計簿から脱退しますか？"
            : pendingConfirm?.kind === "delete"
              ? "家計簿を削除しますか？"
              : pendingConfirm?.kind === "transfer"
                ? "オーナーを移譲しますか？"
                : "メンバーを除名しますか？"
        }
        description={
          pendingConfirm?.kind === "leave"
            ? "この家計簿から脱退すると、再度招待されるまでアクセスできなくなります。"
            : pendingConfirm?.kind === "delete"
              ? "購入履歴やメンバーを含むすべてのデータが削除されます。この操作は取り消せません。"
              : pendingConfirm?.kind === "transfer"
                ? `${pendingConfirm.displayName}にオーナー権限を移譲します。`
                : "このメンバーを家計簿から除名します。この操作は取り消せません。"
        }
        confirmLabel={
          pendingConfirm?.kind === "leave"
            ? "脱退する"
            : pendingConfirm?.kind === "delete"
              ? "削除する"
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
          } else if (pendingConfirm.kind === "delete") {
            void handleDelete();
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
