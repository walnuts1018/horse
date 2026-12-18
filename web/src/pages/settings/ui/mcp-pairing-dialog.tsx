import { Dialog } from "@base-ui/react/dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type RefObject } from "react";

import {
  approveMcpPairing,
  cancelMcpPairing,
  createMcpPairing,
  readMcpPairing,
  type McpPairing,
  type McpPairingCode,
} from "../api/mcp-account-link";

import styles from "./manage-mcp-grants.module.css";

const expiresAt = (pairing: McpPairing | McpPairingCode) => Date.parse(pairing.expiresAt);
const expiryLabel = new Intl.DateTimeFormat("ja-JP", {
  hour: "numeric",
  minute: "2-digit",
  second: "2-digit",
});
const pollingInterval = 2_000;

type Operation = "create" | "approve" | "cancel";

export function McpPairingDialog({
  householdId,
  viewerId,
  actionRef,
  onClose,
  onLinked,
}: {
  householdId: string;
  viewerId: string;
  actionRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
  onLinked: () => Promise<void>;
}) {
  const queryClient = useQueryClient();
  const codeId = useId();
  const [issued, setIssued] = useState<McpPairingCode | null>(null);
  const [expired, setExpired] = useState(false);
  const [problem, setProblem] = useState("");
  const [copyStatus, setCopyStatus] = useState("");
  const [pending, setPending] = useState<Operation | null>(null);
  const inFlight = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const statusKey = ["mcp-pairing", viewerId, householdId] as const;
  const query = useQuery({
    queryKey: statusKey,
    queryFn: ({ signal }) => readMcpPairing(signal),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: Boolean(issued && !expired),
    refetchOnReconnect: Boolean(issued && !expired),
    refetchInterval: (current) => {
      const observed = current.state.data;
      return issued &&
        observed?.id === issued.id &&
        !expired &&
        Date.now() < Math.min(expiresAt(issued), expiresAt(observed))
        ? pollingInterval
        : false;
    },
  });
  const observed = query.data ?? null;
  const ownPairing = observed && observed.id === issued?.id ? observed : null;
  const deadline = ownPairing
    ? Math.min(expiresAt(ownPairing), expiresAt(issued ?? ownPairing))
    : null;
  const secret = ownPairing && !expired ? issued : null;
  const clientId = !query.isError && secret ? ownPairing?.clientId : null;
  const replaced = issued && !ownPairing && !query.isError;
  const canCancel = observed && (!issued || ownPairing);

  useEffect(() => {
    if (deadline === null || expired) return;
    const timer = window.setTimeout(
      () => {
        setExpired(true);
        setCopyStatus("");
      },
      Math.max(0, deadline - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [deadline, expired]);

  const submit = async (operation: Operation) => {
    if (inFlight.current) return;
    if (operation === "create" && (query.isFetching || query.isError || observed)) return;
    if (
      operation === "approve" &&
      (!ownPairing || !clientId || deadline === null || Date.now() >= deadline)
    ) {
      return;
    }
    if (operation === "cancel" && !canCancel) return;

    inFlight.current = true;
    setPending(operation);
    setProblem("");
    setCopyStatus("");
    try {
      await queryClient.cancelQueries({ queryKey: statusKey, exact: true });
      switch (operation) {
        case "create": {
          const value = await createMcpPairing(householdId);
          setIssued(value);
          setExpired(false);
          queryClient.setQueryData<McpPairing>(statusKey, {
            id: value.id,
            expiresAt: value.expiresAt,
            clientId: null,
          });
          break;
        }
        case "approve":
          if (ownPairing) await approveMcpPairing(ownPairing.id);
          await onLinked();
          onClose();
          break;
        case "cancel":
          if (observed) await cancelMcpPairing(observed.id);
          setIssued(null);
          setExpired(false);
          queryClient.setQueryData(statusKey, null);
          break;
      }
    } catch {
      setProblem(
        {
          create: "コードを発行できませんでした。",
          approve: "アカウントを連携できませんでした。",
          cancel: "コードを取り消せませんでした。",
        }[operation],
      );
      void query.refetch();
      if (operation === "approve") {
        void queryClient.invalidateQueries({ queryKey: ["mcp-account-link", viewerId] });
      }
    } finally {
      inFlight.current = false;
      setPending(null);
    }
  };

  const copy = async () => {
    if (!secret || deadline === null || Date.now() >= deadline) return;
    try {
      await navigator.clipboard.writeText(secret.code);
      setCopyStatus("コピーしました。");
    } catch {
      input.current?.select();
      setCopyStatus("コードを選択しました。");
    }
  };

  const status = problem
    ? problem
    : query.isError
      ? "連携状況を確認できませんでした。"
      : query.isPending
        ? "連携状況を確認中…"
        : expired
          ? "コードの有効期限が切れました。"
          : replaced
            ? "発行したコードは無効になりました。"
            : clientId
              ? "接続先を確認して承認してください。"
              : secret
                ? copyStatus || "AIアプリにコードを入力してください。"
                : observed
                  ? "発行済みのコードがあります。"
                  : "";

  return (
    <Dialog.Root
      open
      disablePointerDismissal
      onOpenChange={(open) => {
        if (!open && !inFlight.current) onClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className={`panel dialog-popup ${styles.pairing}`}
          initialFocus={heading}
          finalFocus={actionRef}
        >
          <Dialog.Title ref={heading} tabIndex={-1}>
            アカウント連携
          </Dialog.Title>
          <div className={styles.pairingCode}>
            {secret ? (
              <>
                <label htmlFor={codeId}>連携コード</label>
                <input
                  id={codeId}
                  ref={input}
                  value={secret.code}
                  readOnly
                  autoComplete="off"
                  spellCheck={false}
                />
                <button type="button" className="button" onClick={() => void copy()}>
                  コピー
                </button>
              </>
            ) : null}
          </div>
          <div className={styles.pairingDetails}>
            {observableDetails(ownPairing && !expired ? ownPairing : observed, clientId)}
          </div>
          <output
            className={styles.pairingFeedback}
            data-error={problem || query.isError ? "" : undefined}
          >
            {status}
          </output>
          <div className={styles.actions}>
            <Dialog.Close type="button" className="button" disabled={pending !== null}>
              閉じる
            </Dialog.Close>
            {canCancel && (
              <button
                type="button"
                className="button"
                disabled={pending !== null}
                onClick={() => void submit("cancel")}
              >
                {ownPairing ? "コードを取消" : "発行済みコードを取消"}
              </button>
            )}
            {query.isError && (
              <button
                type="button"
                className="button"
                disabled={pending !== null || query.isFetching}
                onClick={() => void query.refetch()}
              >
                再読み込み
              </button>
            )}
            {ownPairing ? (
              <button
                type="button"
                className="button button-primary"
                disabled={pending !== null || !clientId}
                onClick={() => void submit("approve")}
              >
                連携を承認
              </button>
            ) : !observed && !query.isError ? (
              <button
                type="button"
                className="button button-primary"
                disabled={pending !== null || query.isFetching}
                onClick={() => void submit("create")}
              >
                コードを発行
              </button>
            ) : null}
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function observableDetails(pairing: McpPairing | null, clientId: string | null | undefined) {
  return (
    <>
      {pairing && (
        <div>
          <span>有効期限 </span>
          <time dateTime={pairing.expiresAt}>{expiryLabel.format(expiresAt(pairing))}</time>
        </div>
      )}
      {clientId && (
        <div>
          <span>クライアントID </span>
          <code>{clientId}</code>
        </div>
      )}
    </>
  );
}
