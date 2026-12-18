import { AlertDialog } from "@base-ui/react/alert-dialog";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { errorMessage } from "../../../shared/lib";
import { removeMcpAccountLink, startMcpAccountLink } from "../api/mcp-account-link";

import styles from "./manage-mcp-grants.module.css";

export function McpAccountLink({
  householdId,
  viewerId,
  linked,
  linkFailed,
}: {
  householdId: string;
  viewerId: string;
  linked: boolean;
  linkFailed: boolean;
}) {
  const queryClient = useQueryClient();
  const [unlinkOpen, setUnlinkOpen] = useState(false);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const actionRef = useRef<HTMLButtonElement>(null);
  const feedbackRef = useRef<HTMLOutputElement>(null);
  const confirmedUnlink = useRef(false);
  const inFlight = useRef(false);

  const start = useMutation({
    mutationFn: () => startMcpAccountLink(householdId),
    onSuccess: (url) => window.location.assign(url),
  });
  const unlink = useMutation({
    mutationFn: removeMcpAccountLink,
    async onSuccess() {
      const linkKey = ["mcp-account-link", viewerId] as const;
      await queryClient.cancelQueries({ queryKey: linkKey });
      queryClient.setQueryData(linkKey, false);
      queryClient.removeQueries({ queryKey: ["mcp-grants"] });
      queryClient.removeQueries({ queryKey: ["mcp-client-candidates"] });
    },
  });
  const pending = start.isPending || start.isSuccess || unlink.isPending;
  const error = unlink.error ?? start.error;
  const callbackFailed = linkFailed && !linked && !pending && !unlink.isSuccess;
  const status = error
    ? errorMessage(error)
    : start.isPending || start.isSuccess
      ? "連携画面を開いています。"
      : unlink.isPending
        ? "連携を解除しています。"
        : unlink.isSuccess
          ? "連携を解除しました。"
          : callbackFailed
            ? "連携を完了できませんでした。もう一度お試しください。"
            : "";

  const begin = () => {
    if (inFlight.current || pending) return;
    inFlight.current = true;
    unlink.reset();
    start.mutate(undefined, {
      onSettled: () => {
        inFlight.current = false;
      },
    });
  };

  const confirmUnlink = () => {
    if (inFlight.current || pending) return;
    inFlight.current = true;
    start.reset();
    confirmedUnlink.current = true;
    setUnlinkOpen(false);
    unlink.mutate(undefined, {
      onSettled: () => {
        inFlight.current = false;
      },
    });
  };

  return (
    <div className={styles.accountLink}>
      <div className={styles.actions}>
        <span>{linked ? "アカウント連携済み" : "アカウント未連携"}</span>
        <button
          ref={actionRef}
          type="button"
          className={linked ? "button" : "button button-primary"}
          disabled={pending}
          onClick={
            linked
              ? () => {
                  confirmedUnlink.current = false;
                  setUnlinkOpen(true);
                }
              : begin
          }
        >
          {linked ? "連携を解除" : "アカウントを連携"}
        </button>
      </div>
      <output
        ref={feedbackRef}
        tabIndex={-1}
        className={styles.feedback}
        data-error={error || callbackFailed ? "" : undefined}
      >
        {status}
      </output>
      <AlertDialog.Root open={unlinkOpen} onOpenChange={setUnlinkOpen}>
        <AlertDialog.Portal>
          <AlertDialog.Backdrop className={styles.backdrop} />
          <AlertDialog.Popup
            className={`panel ${styles.dialog}`}
            initialFocus={cancelRef}
            finalFocus={() => (confirmedUnlink.current ? feedbackRef.current : actionRef.current)}
          >
            <AlertDialog.Title>アカウントの連携を解除しますか？</AlertDialog.Title>
            <AlertDialog.Description>
              すべての家計簿で、このアカウントからAIアプリに付与した許可が取り消されます。
            </AlertDialog.Description>
            <div className={styles.actions}>
              <AlertDialog.Close ref={cancelRef} type="button" className="button">
                戻る
              </AlertDialog.Close>
              <button type="button" className="button button-primary" onClick={confirmUnlink}>
                連携を解除
              </button>
            </div>
          </AlertDialog.Popup>
        </AlertDialog.Portal>
      </AlertDialog.Root>
    </div>
  );
}
