import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { errorMessage } from "../../../shared/lib";
import { ConfirmDialog } from "../../../shared/ui";
import { removeMcpAccountLink } from "../api/mcp-account-link";
import { McpPairingDialog } from "./mcp-pairing-dialog";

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
  const [pairingOpen, setPairingOpen] = useState(false);
  const [unlinkOpen, setUnlinkOpen] = useState(false);
  const actionRef = useRef<HTMLButtonElement>(null);
  const feedbackRef = useRef<HTMLOutputElement>(null);
  const confirmedUnlink = useRef(false);
  const inFlight = useRef(false);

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
  const pending = unlink.isPending;
  const error = unlink.error;
  const callbackFailed = linkFailed && !linked && !pending && !unlink.isSuccess;
  const status = error
    ? errorMessage(error)
    : pending
      ? "連携を解除しています。"
      : unlink.isSuccess
        ? "連携を解除しました。"
        : callbackFailed
          ? "連携を完了できませんでした。"
          : "";

  const begin = () => {
    unlink.reset();
    setPairingOpen(true);
  };

  const setLinked = async () => {
    const linkKey = ["mcp-account-link", viewerId] as const;
    await queryClient.cancelQueries({ queryKey: linkKey });
    queryClient.setQueryData(linkKey, true);
  };

  const confirmUnlink = () => {
    if (inFlight.current || pending) return;
    inFlight.current = true;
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
      {pairingOpen && !linked && (
        <McpPairingDialog
          key={`${viewerId}:${householdId}`}
          householdId={householdId}
          viewerId={viewerId}
          actionRef={actionRef}
          onClose={() => setPairingOpen(false)}
          onLinked={setLinked}
        />
      )}
      <ConfirmDialog
        open={unlinkOpen}
        onOpenChange={setUnlinkOpen}
        title="アカウントの連携を解除しますか？"
        description="すべての家計簿で、このアカウントからAIアプリに付与した許可が取り消されます。"
        cancelLabel="戻る"
        confirmLabel="連携を解除"
        tone="danger"
        finalFocus={() => (confirmedUnlink.current ? feedbackRef.current : actionRef.current)}
        onConfirm={confirmUnlink}
      />
    </div>
  );
}
