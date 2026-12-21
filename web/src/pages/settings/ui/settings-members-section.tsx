import { Dialog } from "@base-ui/react/dialog";
import { Menu } from "@base-ui/react/menu";
import { Ellipsis, Pencil } from "lucide-react";
import { useId, useRef, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { isValidHouseholdName } from "../../../entities/household";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  renameHouseholdMember,
  leaveHousehold,
  removeHouseholdMember,
  renameHousehold,
  transferHouseholdOwner,
} from "../api/household-members";
import { SettingsEditorDialog } from "./settings-editor-dialog";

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
  const [nameDraft, setNameDraft] = useState<string | null>(null);
  const [renameError, setRenameError] = useState("");
  const renameInput = useRef<HTMLInputElement>(null);
  const renameTrigger = useRef<HTMLButtonElement>(null);
  const closeRenameEditor = () => {
    setNameDraft(null);
    setRenameError("");
    onFormClean("rename-household");
  };
  const [memberEdit, setMemberEdit] = useState<{ id: string; name: string } | null>(null);
  const [editorError, setEditorError] = useState("");
  const memberInput = useRef<HTMLInputElement>(null);
  const memberTrigger = useRef<HTMLButtonElement>(null);
  const menuTrigger = useRef<HTMLElement>(null);
  const menuButtons = useRef(new Map<string, HTMLElement>());
  const closeMemberEditor = () => {
    setMemberEdit(null);
    setEditorError("");
    onFormClean("member-display-name");
  };
  const [confirmationError, setConfirmationError] = useState("");
  const [pendingConfirm, setPendingConfirm] = useState<
    | { kind: "remove"; memberId: string; displayName: string }
    | { kind: "leave" }
    | { kind: "transfer"; memberId: string; displayName: string }
    | null
  >(null);

  const memberHeading = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const canLeave =
    !isOwner || members.some((member) => member.id !== viewerId && member.role === "OWNER");
  const renameHintId = useId();
  const memberHintId = useId();
  const trimmedHouseholdName = nameDraft?.trim() ?? "";
  const invalidHouseholdName =
    Boolean(trimmedHouseholdName) && !isValidHouseholdName(trimmedHouseholdName);
  const unchangedHouseholdName = trimmedHouseholdName === householdName;
  const renameHint = invalidHouseholdName
    ? "家計簿名が長すぎます"
    : !trimmedHouseholdName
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
    if (renameHint || unchangedHouseholdName || !begin(true)) return;
    setRenameError("");
    let saved = false;
    try {
      const renamed = await renameHousehold({ householdId, name: trimmedHouseholdName });
      onRenameCommitted?.(renamed.name);
      saved = true;
      onNotice("家計簿名を変更しました", "success");
      await refresh();
    } catch (error) {
      setRenameError(error instanceof Error ? error.message : "家計簿名を変更できませんでした");
    } finally {
      finish();
      if (saved) closeRenameEditor();
    }
  };

  const handleRenameMember = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!memberEdit || memberHint || unchangedMemberName || !begin(true)) return;
    setEditorError("");
    try {
      await renameHouseholdMember({
        householdId,
        memberId: memberEdit.id,
        displayName: memberEdit.name.trim(),
      });
      closeMemberEditor();
      onNotice("表示名を変更しました", "success");
      await refresh();
    } catch (error) {
      setEditorError(error instanceof Error ? error.message : "表示名を変更できませんでした");
    } finally {
      finish();
    }
  };

  const handleRemove = async (memberId: string) => {
    if (!begin(true)) return;
    setConfirmationError("");
    try {
      await removeHouseholdMember({ householdId, memberId });
      onNotice("メンバーを除名しました", "success");
      await refresh();
      setPendingConfirm(null);
    } catch (error) {
      setConfirmationError(
        error instanceof Error ? error.message : "メンバーを除名できませんでした",
      );
    } finally {
      finish();
    }
  };

  const handleLeave = async () => {
    if (!canLeave || !begin(true)) return;
    setConfirmationError("");
    try {
      await leaveHousehold({ householdId });
      setPendingConfirm(null);
      onLeave();
    } catch (error) {
      setConfirmationError(
        error instanceof Error ? error.message : "家計簿から脱退できませんでした",
      );
    } finally {
      finish();
    }
  };

  const handleTransfer = async (memberId: string, displayName: string) => {
    if (!begin(true)) return;
    setConfirmationError("");
    try {
      await transferHouseholdOwner({ householdId, newOwnerId: memberId });
      onNotice(`${displayName}にオーナーを移譲しました`, "success");
      await refresh();
      setPendingConfirm(null);
    } catch (error) {
      setConfirmationError(
        error instanceof Error ? error.message : "オーナーを移譲できませんでした",
      );
    } finally {
      finish();
    }
  };

  return (
    <section
      className={`panel ${styles.settingsSection}`}
      hidden={hidden}
      aria-labelledby={memberHeading}
    >
      <div className={styles.householdRenameBlock}>
        <div className={styles.settingIdentity}>
          <div>
            <span className={styles.householdNameLabel}>家計簿名</span>
            <strong>{householdName}</strong>
          </div>
          {isOwner && (
            <button
              ref={renameTrigger}
              className="button icon-button"
              type="button"
              aria-label="家計簿名を変更"
              title="家計簿名を変更"
              disabled={disabled || pending}
              onClick={() => setNameDraft(householdName)}
            >
              <Pencil size={16} aria-hidden="true" />
            </button>
          )}
        </div>
        {nameDraft !== null && !hidden && (
          <SettingsEditorDialog
            title="家計簿名を変更"
            initialFocus={renameInput}
            finalFocus={() => renameTrigger.current}
            pending={pending}
            onDismiss={closeRenameEditor}
          >
            <form
              className={styles.settingsEditor}
              data-unsaved-id="rename-household"
              onSubmit={(event) => void handleRename(event)}
            >
              <label>
                家計簿名
                <input
                  ref={renameInput}
                  value={nameDraft}
                  onChange={(event) => setNameDraft(event.currentTarget.value)}
                  readOnly={disabled || pending}
                  aria-invalid={Boolean(renameHint)}
                  aria-describedby={renameHint || unchangedHouseholdName ? renameHintId : undefined}
                  required
                />
              </label>
              {(renameHint || unchangedHouseholdName) && (
                <small id={renameHintId}>{renameHint || "名前は変更されていません。"}</small>
              )}
              {renameError && <InlineError message={renameError} />}
              <div className={styles.settingsEditorActions}>
                <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button
                  type="submit"
                  className="button button-primary"
                  disabled={disabled || pending || unchangedHouseholdName || Boolean(renameHint)}
                >
                  {pending ? "保存中…" : "保存"}
                </button>
              </div>
            </form>
          </SettingsEditorDialog>
        )}
      </div>
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2 id={memberHeading} ref={heading} tabIndex={-1}>
          メンバー
        </h2>
        <span className="count-badge">{members.length}</span>
      </div>
      <ul className={styles.memberList}>
        {members.map((member) => {
          const own = member.id === viewerId;
          return (
            <li className={styles.memberRow} key={member.id}>
              <div className={styles.memberSummary}>
                <div className="profile-avatar" aria-hidden="true">
                  {Array.from(member.displayName)[0]}
                </div>
                <div>
                  <b>{member.displayName}</b>
                  <small>
                    {own ? "自分 · " : ""}
                    {member.role === "OWNER" ? "オーナー" : "メンバー"}
                    {member.loginLinked === false ? " · ログイン未連携" : ""}
                  </small>
                </div>
              </div>
              {(own || isOwner) && (
                <div className={styles.memberButtons}>
                  <button
                    className="button icon-button"
                    type="button"
                    aria-label={member.displayName + "の表示名を変更"}
                    disabled={disabled || pending}
                    onClick={(event) => {
                      memberTrigger.current = event.currentTarget;
                      setEditorError("");
                      setMemberEdit({ id: member.id, name: member.displayName });
                    }}
                  >
                    <Pencil size={16} aria-hidden="true" />
                  </button>
                  <Menu.Root>
                    <Menu.Trigger
                      type="button"
                      className="button icon-button"
                      aria-label={member.displayName + "のその他の操作"}
                      disabled={disabled || pending}
                      ref={(element: HTMLElement | null) => {
                        if (element) menuButtons.current.set(member.id, element);
                        else menuButtons.current.delete(member.id);
                      }}
                    >
                      <Ellipsis size={18} aria-hidden="true" />
                    </Menu.Trigger>
                    <Menu.Portal>
                      <Menu.Positioner className="floating-positioner" align="end" sideOffset={6}>
                        <Menu.Popup className={"household-menu " + styles.householdMenu}>
                          {own ? (
                            <Menu.Item
                              disabled={!canLeave}
                              onClick={() => {
                                menuTrigger.current = menuButtons.current.get(member.id) ?? null;
                                setConfirmationError("");
                                setPendingConfirm({ kind: "leave" });
                              }}
                            >
                              {canLeave ? "家計簿から脱退" : "脱退するにはオーナーの変更が必要"}
                            </Menu.Item>
                          ) : (
                            <>
                              {member.loginLinked === true && (
                                <Menu.Item
                                  onClick={() => {
                                    menuTrigger.current =
                                      menuButtons.current.get(member.id) ?? null;
                                    setConfirmationError("");
                                    setPendingConfirm({
                                      kind: "transfer",
                                      memberId: member.id,
                                      displayName: member.displayName,
                                    });
                                  }}
                                >
                                  オーナーを移譲
                                </Menu.Item>
                              )}
                              <Menu.Item
                                onClick={() => {
                                  menuTrigger.current = menuButtons.current.get(member.id) ?? null;
                                  setConfirmationError("");
                                  setPendingConfirm({
                                    kind: "remove",
                                    memberId: member.id,
                                    displayName: member.displayName,
                                  });
                                }}
                              >
                                メンバーから除名
                              </Menu.Item>
                            </>
                          )}
                        </Menu.Popup>
                      </Menu.Positioner>
                    </Menu.Portal>
                  </Menu.Root>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {memberEdit && !hidden && (
        <SettingsEditorDialog
          title="表示名を変更"
          description={originalMemberName}
          initialFocus={memberInput}
          finalFocus={() => memberTrigger.current}
          pending={pending}
          onDismiss={closeMemberEditor}
        >
          <form
            className={styles.settingsEditor}
            data-unsaved-id="member-display-name"
            onSubmit={(event) => void handleRenameMember(event)}
          >
            <label>
              表示名
              <input
                ref={memberInput}
                value={memberEdit.name}
                onChange={(event) =>
                  setMemberEdit({ id: memberEdit.id, name: event.currentTarget.value })
                }
                readOnly={disabled || pending}
                aria-invalid={Boolean(memberHint)}
                aria-describedby={memberHint ? memberHintId : undefined}
                required
              />
            </label>
            {memberHint && <small id={memberHintId}>{memberHint}</small>}
            {editorError && <InlineError message={editorError} />}
            <div className={styles.settingsEditorActions}>
              <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                キャンセル
              </Dialog.Close>
              <button
                type="submit"
                className="button button-primary"
                disabled={disabled || pending || unchangedMemberName || Boolean(memberHint)}
              >
                {pending ? "保存中…" : unchangedMemberName ? "変更なし" : "保存"}
              </button>
            </div>
          </form>
        </SettingsEditorDialog>
      )}
      <ConfirmDialog
        open={!hidden && pendingConfirm !== null}
        onOpenChange={(open) => {
          if (!open && !pendingRef.current) setPendingConfirm(null);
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
              ? `${pendingConfirm.displayName}がオーナーになり、あなたはメンバーになります。`
              : pendingConfirm
                ? `${pendingConfirm.displayName}を家計簿から除名します。`
                : ""
        }
        confirmLabel={
          pendingConfirm?.kind === "leave"
            ? pending
              ? "脱退中…"
              : "脱退する"
            : pendingConfirm?.kind === "transfer"
              ? pending
                ? "変更中…"
                : "移譲する"
              : pending
                ? "除名中…"
                : "除名する"
        }
        tone={pendingConfirm?.kind === "transfer" ? "primary" : "danger"}
        confirmDisabled={disabled || pending}
        cancelDisabled={disabled || pending}
        finalFocus={() =>
          menuTrigger.current?.isConnected && !menuTrigger.current.matches(":disabled")
            ? menuTrigger.current
            : heading.current
        }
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
      >
        {confirmationError && <InlineError message={confirmationError} />}
      </ConfirmDialog>
    </section>
  );
}
