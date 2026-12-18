import { Plus } from "lucide-react";
import { useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import {
  addHouseholdMember,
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
  onLeave: () => void;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
}) {
  const [pending, setPending] = useState(false);
  const [nameDraft, setNameDraft] = useState(householdName);
  const [prevHouseholdName, setPrevHouseholdName] = useState(householdName);
  const [newMemberName, setNewMemberName] = useState("");

  if (householdName !== prevHouseholdName) {
    setPrevHouseholdName(householdName);
    setNameDraft(householdName);
  }

  const handleRename = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = nameDraft.trim();
    if (pending || !trimmed || trimmed === householdName) return;
    setPending(true);
    try {
      await renameHousehold({ householdId, name: trimmed });
      await onRefresh();
      onNotice("家計簿名を変更しました", "success");
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "家計簿名を変更できませんでした", "error");
    } finally {
      setPending(false);
    }
  };

  const handleAddMember = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = newMemberName.trim();
    if (pending || !trimmed) return;
    setPending(true);
    try {
      await addHouseholdMember({ householdId, displayName: trimmed });
      setNewMemberName("");
      await onRefresh();
      onNotice(`${trimmed}を追加しました`, "success");
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "メンバーを追加できませんでした", "error");
    } finally {
      setPending(false);
    }
  };

  const handleRemove = async (memberId: string) => {
    if (pending || !window.confirm("このメンバーを家計簿から除名しますか？")) return;
    setPending(true);
    try {
      await removeHouseholdMember({ householdId, memberId });
      await onRefresh();
      onNotice("メンバーを除名しました", "success");
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "メンバーを除名できませんでした", "error");
    } finally {
      setPending(false);
    }
  };

  const handleLeave = async () => {
    if (pending || !window.confirm("この家計簿から脱退しますか？")) return;
    setPending(true);
    try {
      await leaveHousehold({ householdId });
      onLeave();
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "家計簿から脱退できませんでした", "error");
    } finally {
      setPending(false);
    }
  };

  const handleTransfer = async (memberId: string, displayName: string) => {
    if (pending || !window.confirm(`${displayName}にオーナーを移譲しますか？`)) return;
    setPending(true);
    try {
      await transferHouseholdOwner({ householdId, newOwnerId: memberId });
      await onRefresh();
      onNotice(`${displayName}にオーナーを移譲しました`, "success");
    } catch (error) {
      onNotice(error instanceof Error ? error.message : "オーナーを移譲できませんでした", "error");
    } finally {
      setPending(false);
    }
  };

  return (
    <section className={`panel ${styles.settingsSection} ${styles.memberSection}`} hidden={hidden}>
      {isOwner && (
        <div className={styles.householdRenameBlock}>
          <div className={`panel-heading ${styles.panelHeading}`}>
            <h2>家計簿名</h2>
          </div>
          <form className="inline-create" onSubmit={(event) => void handleRename(event)}>
            <label>
              名前
              <input
                value={nameDraft}
                onChange={(event) => setNameDraft(event.currentTarget.value)}
                disabled={disabled || pending}
                maxLength={120}
                required
              />
            </label>
            <button
              type="submit"
              className="button button-soft"
              disabled={
                disabled || pending || !nameDraft.trim() || nameDraft.trim() === householdName
              }
            >
              名前を変更
            </button>
          </form>
        </div>
      )}
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2>メンバー</h2>
        <span className="count-badge">{members.length}</span>
      </div>
      {isOwner && (
        <form className="inline-create" onSubmit={(event) => void handleAddMember(event)}>
          <label>
            新しいメンバー名
            <input
              value={newMemberName}
              onChange={(event) => setNewMemberName(event.currentTarget.value)}
              placeholder="例: パートナー"
              disabled={disabled || pending}
              maxLength={120}
              required
            />
          </label>
          <button
            type="submit"
            className="button button-primary"
            disabled={disabled || pending || !newMemberName.trim()}
          >
            <Plus size={16} aria-hidden="true" />
            メンバーを追加
          </button>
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
                onClick={() => void handleLeave()}
              >
                脱退
              </button>
            ) : isOwner ? (
              <>
                <button
                  className="button button-outline"
                  type="button"
                  disabled={disabled || pending}
                  onClick={() => void handleTransfer(member.id, member.displayName)}
                >
                  オーナーを移譲
                </button>
                <button
                  className="button button-danger-outline"
                  type="button"
                  disabled={disabled || pending}
                  onClick={() => void handleRemove(member.id)}
                >
                  除名
                </button>
              </>
            ) : null}
          </div>
        </div>
      ))}
    </section>
  );
}
