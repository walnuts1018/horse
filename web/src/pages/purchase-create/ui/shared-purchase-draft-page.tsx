import { useCallback, useEffect, useRef, useState } from "react";
import { useLazyLoadQuery } from "react-relay";

import type { Household, SharedPurchaseDraftQuery } from "../../../shared/api";

import {
  updateSharedPurchaseDraft,
  type SharedPurchaseDraftRecord,
} from "../api/shared-purchase-draft";
import {
  decodeSharedPurchaseDraft,
  encodeSharedPurchaseDraft,
} from "../model/shared-purchase-draft";
import { sharedPurchaseDraftQuery } from "../model/shared-purchase-draft-operations";
import {
  clearSharedPurchaseDraftRecovery,
  decideSharedPurchaseDraftRecovery,
  readSharedPurchaseDraftRecovery,
  rebaseSharedPurchaseDraftRecovery,
  writeSharedPurchaseDraftRecovery,
} from "../model/shared-purchase-draft-recovery";
import { useSharedPurchaseDraftUpdates } from "../model/use-shared-purchase-draft-updates";
import { PurchaseCreatePage } from "./purchase-create-page";

type SharedPurchaseDraftPageProps = {
  household: Household;
  memberId: string;
  draftId: string;
  onBack: () => void;
  onQueued: (idempotencyKey: string) => void;
  onUnsavedChanges: (unsaved: boolean) => void;
};

export function SharedPurchaseDraftPage(props: SharedPurchaseDraftPageProps) {
  const data = useLazyLoadQuery<SharedPurchaseDraftQuery>(
    sharedPurchaseDraftQuery,
    { id: props.draftId },
    { fetchPolicy: "network-only" },
  );
  const record = data.sharedPurchaseDraft;
  if (!record || record.householdId !== props.household.id)
    return (
      <div className="loading-screen" role="alert">
        <span>共有下書きを開けません</span>
      </div>
    );
  return <SharedPurchaseDraftEditor key={record.id} {...props} record={record} />;
}

function SharedPurchaseDraftEditor({
  household,
  memberId,
  onBack,
  onQueued,
  onUnsavedChanges,
  record,
}: SharedPurchaseDraftPageProps & { record: SharedPurchaseDraftRecord }) {
  const [initial] = useState(() => decodeSharedPurchaseDraft(record.payload));
  const [initialPayload] = useState(() => encodeSharedPurchaseDraft(initial));
  const [editorDraft, setEditorDraft] = useState(initial);
  const [editorKey, setEditorKey] = useState(0);
  const [latestPayload, setLatestPayload] = useState(initialPayload);
  const latestPayloadRef = useRef(initialPayload);
  const savedPayloadRef = useRef(initialPayload);
  const inFlight = useRef(false);
  const deferredServerDraft = useRef<{ revision: number; apply: () => void } | null>(null);
  const [conflictRecord, setConflictRecord] = useState<SharedPurchaseDraftRecord | null>(null);
  const conflictRecordRef = useRef<SharedPurchaseDraftRecord | null>(null);
  const serverRevisionRef = useRef(record.revision);
  const recoveryBaseRevisionRef = useRef(record.revision);
  const didInitializeRecovery = useRef(false);
  const [recoveryInitialized, setRecoveryInitialized] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [recoveryError, setRecoveryError] = useState("");
  const [submissionQueued, setSubmissionQueued] = useState(false);

  useEffect(() => {
    if (didInitializeRecovery.current) return;
    didInitializeRecovery.current = true;
    try {
      const recovery = readSharedPurchaseDraftRecovery(record.id, household.id);
      if (!recovery) return;
      const recoveryDraft = decodeSharedPurchaseDraft(recovery.payload);
      const recoveryPayload = encodeSharedPurchaseDraft(recoveryDraft);
      const decision = decideSharedPurchaseDraftRecovery(
        { ...recovery, payload: recoveryPayload },
        record.revision,
        initialPayload,
      );
      if (decision === "clear") {
        clearSharedPurchaseDraftRecovery(record.id, household.id, recovery.payload);
      } else {
        recoveryBaseRevisionRef.current = recovery.baseRevision;
        latestPayloadRef.current = recoveryPayload;
        setLatestPayload(recoveryPayload);
        setEditorDraft(recoveryDraft);
        onUnsavedChanges(true);
        if (decision === "conflict") {
          conflictRecordRef.current = record;
          setConflictRecord(record);
        }
      }
    } catch {
      setRecoveryError("端末に保存した共有下書きを復元できませんでした。");
    } finally {
      setRecoveryInitialized(true);
    }
  }, [household.id, initialPayload, onUnsavedChanges, record]);

  const receiveServerDraft = useCallback(
    (serverDraft: SharedPurchaseDraftRecord) => {
      if (serverDraft.revision <= serverRevisionRef.current) return;
      const serverDraftValue = decodeSharedPurchaseDraft(serverDraft.payload);
      const serverPayload = encodeSharedPurchaseDraft(serverDraftValue);
      const apply = () => {
        if (serverDraft.revision <= serverRevisionRef.current) return;
        serverRevisionRef.current = serverDraft.revision;
        if (conflictRecordRef.current) {
          conflictRecordRef.current = serverDraft;
          setConflictRecord(serverDraft);
          return;
        }
        if (
          latestPayloadRef.current !== serverPayload &&
          latestPayloadRef.current !== savedPayloadRef.current
        ) {
          conflictRecordRef.current = serverDraft;
          setConflictRecord(serverDraft);
          onUnsavedChanges(true);
          return;
        }
        savedPayloadRef.current = serverPayload;
        clearSharedPurchaseDraftRecovery(record.id, household.id, serverPayload);
        setRecoveryError("");
        setSaveError("");
        recoveryBaseRevisionRef.current = serverDraft.revision;
        if (latestPayloadRef.current !== serverPayload) {
          latestPayloadRef.current = serverPayload;
          setLatestPayload(serverPayload);
          setEditorDraft(serverDraftValue);
          setEditorKey((key) => key + 1);
        }
        onUnsavedChanges(false);
      };
      // 保存結果より先に通知が届くことがあるため、保存済みリビジョンが確定してから競合を判定する。
      if (!inFlight.current) apply();
      else if (serverDraft.revision > (deferredServerDraft.current?.revision ?? -1)) {
        deferredServerDraft.current = { revision: serverDraft.revision, apply };
      }
    },
    [household.id, onUnsavedChanges, record.id],
  );

  const {
    status: remote,
    isBlocked: isRemoteBlocked,
    retry: retryRemote,
  } = useSharedPurchaseDraftUpdates({
    enabled: recoveryInitialized && !submissionQueued,
    draftId: record.id,
    householdId: household.id,
    revision: serverRevisionRef,
    onDraft: receiveServerDraft,
  });

  const savePayload = useCallback(
    async (payload: string, expectedRevision = serverRevisionRef.current) => {
      if (inFlight.current || isRemoteBlocked()) return;
      inFlight.current = true;
      setSaving(true);
      setSaveError("");
      try {
        const result = await updateSharedPurchaseDraft({
          id: record.id,
          expectedRevision,
          payload,
        });
        if (result.draft.revision < serverRevisionRef.current) return;
        serverRevisionRef.current = result.draft.revision;
        if (
          result.conflict &&
          encodeSharedPurchaseDraft(decodeSharedPurchaseDraft(result.draft.payload)) !== payload
        ) {
          conflictRecordRef.current = result.draft;
          setConflictRecord(result.draft);
          onUnsavedChanges(true);
          return;
        }
        savedPayloadRef.current = payload;
        if (latestPayloadRef.current === payload) {
          clearSharedPurchaseDraftRecovery(record.id, household.id, payload);
          setRecoveryError("");
          onUnsavedChanges(false);
        } else {
          rebaseSharedPurchaseDraftRecovery(
            record.id,
            household.id,
            latestPayloadRef.current,
            recoveryBaseRevisionRef.current,
            result.draft.revision,
          );
        }
        recoveryBaseRevisionRef.current = result.draft.revision;
      } catch (reason) {
        setSaveError(reason instanceof Error ? reason.message : "共有下書きを保存できません");
      } finally {
        inFlight.current = false;
        setSaving(false);
        const deferred = deferredServerDraft.current;
        deferredServerDraft.current = null;
        deferred?.apply();
      }
    },
    [household.id, isRemoteBlocked, onUnsavedChanges, record.id],
  );

  useEffect(() => {
    if (
      !recoveryInitialized ||
      submissionQueued ||
      conflictRecord ||
      remote.kind !== "ready" ||
      saving ||
      saveError ||
      latestPayload === savedPayloadRef.current
    )
      return;
    const timer = window.setTimeout(() => {
      if (!conflictRecordRef.current && latestPayloadRef.current !== savedPayloadRef.current) {
        void savePayload(latestPayloadRef.current);
      }
    }, 500);
    return () => window.clearTimeout(timer);
  }, [
    conflictRecord,
    latestPayload,
    recoveryInitialized,
    remote.kind,
    saveError,
    savePayload,
    saving,
    submissionQueued,
  ]);

  const updateLocalDraft = useCallback(
    (draft: Parameters<typeof encodeSharedPurchaseDraft>[0]) => {
      const payload = encodeSharedPurchaseDraft(draft);
      latestPayloadRef.current = payload;
      const recovered = writeSharedPurchaseDraftRecovery({
        draftId: record.id,
        householdId: household.id,
        baseRevision: recoveryBaseRevisionRef.current,
        payload,
      });
      setRecoveryError(recovered ? "" : "共有下書きを端末に保存できません");
      setLatestPayload(payload);
      if (payload !== savedPayloadRef.current || conflictRecordRef.current || inFlight.current)
        onUnsavedChanges(true);
      else {
        clearSharedPurchaseDraftRecovery(record.id, household.id, payload);
        recoveryBaseRevisionRef.current = serverRevisionRef.current;
        onUnsavedChanges(false);
      }
    },
    [household.id, onUnsavedChanges, record.id],
  );

  const useServerDraft = useCallback(() => {
    if (!conflictRecord || conflictRecordRef.current !== conflictRecord || isRemoteBlocked()) {
      return;
    }
    const next = decodeSharedPurchaseDraft(conflictRecord.payload);
    const payload = encodeSharedPurchaseDraft(next);
    clearSharedPurchaseDraftRecovery(record.id, household.id, latestPayloadRef.current);
    setRecoveryError("");
    recoveryBaseRevisionRef.current = conflictRecord.revision;
    conflictRecordRef.current = null;
    savedPayloadRef.current = payload;
    latestPayloadRef.current = payload;
    setConflictRecord(null);
    setEditorDraft(next);
    setLatestPayload(payload);
    setEditorKey((key) => key + 1);
    setSaveError("");
    onUnsavedChanges(false);
  }, [conflictRecord, household.id, isRemoteBlocked, onUnsavedChanges, record.id]);

  const keepLocalDraft = useCallback(() => {
    if (!conflictRecord || conflictRecordRef.current !== conflictRecord || isRemoteBlocked()) {
      return;
    }
    const expectedRevision = conflictRecord.revision;
    const localPayload = latestPayloadRef.current;
    rebaseSharedPurchaseDraftRecovery(
      record.id,
      household.id,
      localPayload,
      recoveryBaseRevisionRef.current,
      expectedRevision,
    );
    recoveryBaseRevisionRef.current = expectedRevision;
    savedPayloadRef.current = encodeSharedPurchaseDraft(
      decodeSharedPurchaseDraft(conflictRecord.payload),
    );
    conflictRecordRef.current = null;
    setConflictRecord(null);
    void savePayload(latestPayloadRef.current, expectedRevision);
  }, [conflictRecord, household.id, isRemoteBlocked, record.id, savePayload]);

  const retrySave = useCallback(() => {
    if (conflictRecordRef.current || isRemoteBlocked()) return;
    if (latestPayloadRef.current === savedPayloadRef.current) setSaveError("");
    else void savePayload(latestPayloadRef.current);
  }, [isRemoteBlocked, savePayload]);

  const queuePurchase = useCallback(
    (idempotencyKey: string) => {
      clearSharedPurchaseDraftRecovery(record.id, household.id, latestPayloadRef.current);
      setRecoveryError("");
      setSubmissionQueued(true);
      onQueued(idempotencyKey);
    },
    [household.id, onQueued, record.id],
  );

  const sharedSync = {
    syncing: saving || remote.kind === "reading",
    canResolveConflict: remote.kind === "ready" && !saving,
    serverDraft: conflictRecord ? decodeSharedPurchaseDraft(conflictRecord.payload) : undefined,
    failure:
      remote.kind === "error"
        ? { message: remote.message, retryLabel: "同期を再開", retry: retryRemote }
        : !conflictRecord && remote.kind === "ready" && saveError
          ? { message: saveError, retryLabel: "保存を再試行", retry: retrySave }
          : undefined,
    recoveryError,
    onUseServer: useServerDraft,
    onKeepMine: keepLocalDraft,
  };

  return recoveryInitialized ? (
    <PurchaseCreatePage
      household={household}
      memberId={memberId}
      sharedDraftId={record.id}
      onBack={onBack}
      onQueued={queuePurchase}
      onUnsavedChanges={onUnsavedChanges}
      sharedDraft={editorDraft}
      sharedDraftKey={editorKey}
      onDraftChange={updateLocalDraft}
      submissionQueued={submissionQueued}
      sharedSync={sharedSync}
    />
  ) : (
    <output className="loading-screen" aria-label="読み込み中" />
  );
}
