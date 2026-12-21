import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";

import type { UnsavedChangesRegistry } from "../household-route-context";

import { acceptHouseholdInvitation } from "../../entities/household";
import { errorMessage } from "../../shared/lib";
import { useConfirm } from "../../shared/ui";

const pendingInvitationStorageKey = "horse:pending-household-invitation";
const pendingInvitationChangeEvent = "horse:pending-household-invitation-change";

function subscribeToPendingInvitation(onStoreChange: () => void) {
  window.addEventListener(pendingInvitationChangeEvent, onStoreChange);
  window.addEventListener("storage", onStoreChange);
  return () => {
    window.removeEventListener(pendingInvitationChangeEvent, onStoreChange);
    window.removeEventListener("storage", onStoreChange);
  };
}

function getPendingInvitationSnapshot() {
  const invite = new URLSearchParams(window.location.hash.slice(1)).get("invite");
  if (invite) return invite;
  try {
    return window.sessionStorage.getItem(pendingInvitationStorageKey) ?? "";
  } catch {
    return "";
  }
}

function getServerPendingInvitationSnapshot() {
  return "";
}

function stripInvitationHash() {
  const hash = new URLSearchParams(window.location.hash.slice(1));
  if (!hash.has("invite")) return;
  hash.delete("invite");
  const remaining = hash.toString();
  const { pathname, search } = window.location;
  window.history.replaceState(
    window.history.state,
    "",
    `${pathname}${search}${remaining ? `#${remaining}` : ""}`,
  );
}

function clearPendingInvitation() {
  try {
    window.sessionStorage.removeItem(pendingInvitationStorageKey);
  } catch {
    // 保存領域が使えない場合もURLの招待は閉じられる。
  }
  stripInvitationHash();
  window.dispatchEvent(new Event(pendingInvitationChangeEvent));
}

export function usePendingInvitation({
  unsavedChangesRegistry,
  onAccepted,
  showNotice,
}: {
  unsavedChangesRegistry: UnsavedChangesRegistry;
  onAccepted: (household: { id: string; name: string }) => void;
  showNotice: (message: string, kind?: "info" | "error" | "success") => void;
}) {
  const pendingInvitation = useSyncExternalStore(
    subscribeToPendingInvitation,
    getPendingInvitationSnapshot,
    getServerPendingInvitationSnapshot,
  );
  const [acceptingInvitation, setAcceptingInvitation] = useState(false);
  const acceptingInvitationRef = useRef(false);
  const confirm = useConfirm();

  useEffect(() => {
    const inviteToken = new URLSearchParams(window.location.hash.slice(1)).get("invite");
    if (!inviteToken) return;
    try {
      window.sessionStorage.setItem(pendingInvitationStorageKey, inviteToken);
      stripInvitationHash();
    } catch {
      // 一時保存できなくても、同じページで確認できるよう招待をURLに残す。
    }
  }, []);

  const dismissPendingInvitation = useCallback(() => {
    if (acceptingInvitationRef.current) return;
    clearPendingInvitation();
  }, []);

  const acceptInvitation = useCallback(async () => {
    if (!pendingInvitation || acceptingInvitationRef.current) return;
    acceptingInvitationRef.current = true;
    try {
      const dirtyIds = unsavedChangesRegistry.getDirtyIds();
      const hadUnsavedChanges = dirtyIds.length > 0;
      if (
        hadUnsavedChanges &&
        !(await confirm({
          title: "未保存の変更を破棄して招待を受け入れますか？",
          confirmLabel: "受け入れる",
          tone: "danger",
        }))
      )
        return;
      if (hadUnsavedChanges) unsavedChangesRegistry.clearAll();
      setAcceptingInvitation(true);
      try {
        const household = await acceptHouseholdInvitation({ token: pendingInvitation });
        clearPendingInvitation();
        onAccepted(household);
      } catch (reason) {
        for (const id of dirtyIds) unsavedChangesRegistry.report(id, true);
        showNotice(errorMessage(reason), "error");
      } finally {
        setAcceptingInvitation(false);
      }
    } finally {
      acceptingInvitationRef.current = false;
    }
  }, [pendingInvitation, unsavedChangesRegistry, onAccepted, showNotice, confirm]);

  return {
    pendingInvitation,
    acceptingInvitation,
    acceptInvitation,
    dismissPendingInvitation,
  };
}
