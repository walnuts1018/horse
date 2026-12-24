import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { fetchQuery, requestSubscription, useRelayEnvironment } from "react-relay";

import type {
  SharedPurchaseDraftChangesSubscription,
  SharedPurchaseDraftQuery,
} from "../../../shared/api";
import type { SharedPurchaseDraftRecord } from "../api/shared-purchase-draft";

import {
  sharedPurchaseDraftChangesSubscription,
  sharedPurchaseDraftQuery,
} from "./shared-purchase-draft-operations";

type RemoteStatus = { kind: "ready" } | { kind: "reading" } | { kind: "error"; message: string };

export function useSharedPurchaseDraftUpdates({
  enabled,
  draftId,
  householdId,
  revision,
  onDraft,
}: {
  enabled: boolean;
  draftId: string;
  householdId: string;
  revision: RefObject<number>;
  onDraft: (draft: SharedPurchaseDraftRecord) => void;
}) {
  const environment = useRelayEnvironment();
  const [status, setStatus] = useState<RemoteStatus>({ kind: "ready" });
  const [retryCount, setRetryCount] = useState(0);
  const blocked = useRef(false);
  const isBlocked = useCallback(() => blocked.current, []);
  const retry = useCallback(() => setRetryCount((count) => count + 1), []);

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    let disconnected = false;
    let pendingRead: { unsubscribe: () => void } | undefined;
    const setRemoteStatus = (next: RemoteStatus) => {
      blocked.current = next.kind !== "ready";
      setStatus(next);
    };
    const readFailed = () => {
      if (!active || disconnected) return;
      setRemoteStatus({ kind: "error", message: "共有下書きの最新版を取得できませんでした。" });
    };
    const readLatest = () => {
      if (!active || disconnected) return;
      pendingRead?.unsubscribe();
      setRemoteStatus({ kind: "reading" });
      pendingRead = fetchQuery<SharedPurchaseDraftQuery>(
        environment,
        sharedPurchaseDraftQuery,
        { id: draftId },
        { fetchPolicy: "network-only" },
      ).subscribe({
        next: ({ sharedPurchaseDraft }) => {
          if (!active || disconnected) return;
          if (
            sharedPurchaseDraft?.id !== draftId ||
            sharedPurchaseDraft.householdId !== householdId
          ) {
            readFailed();
            return;
          }
          try {
            onDraft(sharedPurchaseDraft);
            setRemoteStatus({ kind: "ready" });
          } catch {
            readFailed();
          }
        },
        error: readFailed,
      });
    };
    const disconnect = () => {
      if (!active) return;
      disconnected = true;
      pendingRead?.unsubscribe();
      setRemoteStatus({ kind: "error", message: "共有下書きの更新通知が切断されました。" });
    };

    // 取得前のリビジョンから購読し直すと、再接続と再取得の間に他の利用者が保存しても変更通知を受け取れる。
    const subscription = requestSubscription<SharedPurchaseDraftChangesSubscription>(environment, {
      subscription: sharedPurchaseDraftChangesSubscription,
      variables: { id: draftId, after: String(revision.current) },
      onNext: readLatest,
      onError: disconnect,
      onCompleted: disconnect,
    });
    if (retryCount > 0) readLatest();

    return () => {
      active = false;
      subscription.dispose();
      pendingRead?.unsubscribe();
    };
  }, [draftId, enabled, environment, householdId, onDraft, retryCount, revision]);

  return { status, isBlocked, retry };
}
