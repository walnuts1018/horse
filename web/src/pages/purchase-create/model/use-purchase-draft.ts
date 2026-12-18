import { useCallback, useEffect, useRef, useState } from "react";

import {
  errorMessage,
  loadPurchaseDraftSnapshot,
  savePurchaseDraftIfUnchanged,
  toError,
  type PurchaseDraft,
  type PurchaseDraftRecovery,
} from "../../../shared/lib";

export function createPurchaseDraftWriteQueue() {
  let tail = Promise.resolve();

  return <T>(write: () => Promise<T>) => {
    const pending = tail.then(write);
    tail = pending.then(
      () => {},
      () => {},
    );
    return pending;
  };
}

export function usePurchaseDraft({
  memberId,
  householdId,
  draft,
  restore,
  onLoadError,
  onUnsavedChanges,
  mode = "local",
  initialDraft,
}: {
  memberId: string;
  householdId: string;
  draft: PurchaseDraft;
  restore: (draft: PurchaseDraft) => void;
  onLoadError: (error: Error) => void;
  onUnsavedChanges: (unsaved: boolean) => void;
  mode?: "local" | "shared";
  initialDraft?: PurchaseDraft;
}) {
  const [storageReady, setStorageReady] = useState(false);
  const [draftScope, setDraftScope] = useState<string | null>(null);
  const [hasUnsavedChanges, setHasUnsavedChanges] = useState(false);
  const [savedAt, setSavedAt] = useState<Date | null>(null);
  const [saveError, setSaveError] = useState("");
  const [recoveries, setRecoveries] = useState<PurchaseDraftRecovery[]>([]);
  const [activeRecoveryId, setActiveRecoveryId] = useState<string>();
  const scope = JSON.stringify([memberId, householdId]);
  const draftRef = useRef(draft);
  const restoreRef = useRef(restore);
  const onLoadErrorRef = useRef(onLoadError);
  const onUnsavedChangesRef = useRef(onUnsavedChanges);
  const timer = useRef<number | null>(null);
  const writeDraft = useRef(createPurchaseDraftWriteQueue());
  const localDraft = useRef<{
    scope: string;
    fingerprint: string | null;
    dirty: boolean;
    editorId: string;
    recovery: boolean;
    restoredRecoveryId?: string;
  } | null>(null);
  const initializedSharedScope = useRef<string | null>(null);
  const editVersion = useRef(0);
  const mounted = useRef(false);
  const scopeRef = useRef(scope);

  // refはレンダー中に読み書きすると再レンダーで巻き戻るため、コミット後に最新値を反映する
  useEffect(() => {
    draftRef.current = draft;
    scopeRef.current = scope;
    restoreRef.current = restore;
    onLoadErrorRef.current = onLoadError;
    onUnsavedChangesRef.current = onUnsavedChanges;
  });

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const markUnsaved = useCallback(() => {
    editVersion.current += 1;
    if (localDraft.current) localDraft.current.dirty = true;
    onUnsavedChangesRef.current(true);
    setHasUnsavedChanges(true);
  }, []);

  const persistDraft = useCallback(
    async (current = draftRef.current) => {
      if (mode === "shared") return;
      const session = localDraft.current;
      if (session?.scope !== scope || !session.dirty) return;
      const version = editVersion.current;
      if (mounted.current && scopeRef.current === scope) setSaveError("");
      try {
        await writeDraft.current(async () => {
          if (!session.dirty) return;
          const result = await savePurchaseDraftIfUnchanged(
            memberId,
            householdId,
            session.fingerprint,
            current,
            session.editorId,
            session.recovery,
            session.restoredRecoveryId,
          );
          if (result.saved) {
            session.fingerprint = result.fingerprint;
          } else {
            session.recovery = true;
            const restoredRecoveryId = session.restoredRecoveryId;
            session.restoredRecoveryId = undefined;
            if (mounted.current && scopeRef.current === scope) {
              setActiveRecoveryId(result.entry.id);
              setRecoveries((entries) => [
                result.entry,
                ...entries.filter(({ id }) => id !== result.entry.id && id !== restoredRecoveryId),
              ]);
            }
          }
          if (editVersion.current === version) session.dirty = false;
        });
        if (mounted.current && scopeRef.current === scope && editVersion.current === version) {
          setSavedAt(new Date());
          onUnsavedChangesRef.current(false);
          setHasUnsavedChanges(false);
        }
      } catch (reason) {
        if (mounted.current && scopeRef.current === scope && editVersion.current === version) {
          onUnsavedChangesRef.current(true);
          setSaveError(errorMessage(reason));
          setHasUnsavedChanges(true);
        }
      }
    },
    [memberId, householdId, mode, scope],
  );

  useEffect(() => {
    if (mode !== "shared" || !initialDraft || initializedSharedScope.current === scope) return;
    initializedSharedScope.current = scope;
    restoreRef.current(initialDraft);
    setSavedAt(new Date());
    setDraftScope(scope);
    setStorageReady(true);
  }, [mode, initialDraft, scope]);

  useEffect(() => {
    if (mode === "shared") return;
    let active = true;
    queueMicrotask(() => {
      if (!active) return;
      setStorageReady(false);
      setDraftScope(null);
      void loadPurchaseDraftSnapshot(memberId, householdId)
        .then(({ draft: loaded, fingerprint, recoveries: storedRecoveries }) => {
          if (!active) return;
          localDraft.current = {
            scope,
            fingerprint,
            dirty: false,
            editorId: crypto.randomUUID(),
            recovery: false,
          };
          setRecoveries(storedRecoveries);
          setActiveRecoveryId(undefined);
          if (loaded) {
            restoreRef.current(loaded);
            setSavedAt(new Date());
          }
          setDraftScope(scope);
        })
        .catch((reason) => active && onLoadErrorRef.current(toError(reason)))
        .finally(() => {
          if (active) setStorageReady(true);
        });
    });
    return () => {
      active = false;
    };
  }, [memberId, householdId, mode, scope]);

  useEffect(() => {
    if (mode === "shared") return;
    if (!storageReady || draftScope !== scope) return;
    if (!localDraft.current?.dirty) return;
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = null;
      void persistDraft(draft);
    }, 450);
    return () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, [mode, scope, storageReady, draftScope, draft, persistDraft]);

  useEffect(
    () => () => {
      if (mode === "shared") return;
      if (timer.current !== null) window.clearTimeout(timer.current);
      if (storageReady && draftScope === scope) void persistDraft();
    },
    [mode, storageReady, draftScope, scope, persistDraft],
  );

  const queued = useCallback(
    (fingerprint: string | null | undefined) => {
      if (mode === "shared") return;
      editVersion.current += 1;
      const session = localDraft.current;
      if (session?.scope === scope) {
        session.dirty = false;
        if (fingerprint !== undefined) session.fingerprint = fingerprint;
        if (session.recovery) {
          const submittedRecoveryId = session.restoredRecoveryId ?? session.editorId;
          setRecoveries((entries) => entries.filter(({ id }) => id !== submittedRecoveryId));
          setActiveRecoveryId(undefined);
          session.editorId = crypto.randomUUID();
          session.recovery = false;
          session.restoredRecoveryId = undefined;
        }
      }
      setSaveError("");
      setSavedAt(null);
      onUnsavedChangesRef.current(false);
      setHasUnsavedChanges(false);
    },
    [scope, mode],
  );

  const prepareSubmission = useCallback(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    return writeDraft.current(async () => {
      if (mode === "shared") return { preserveLocalDraft: true };
      const session = localDraft.current;
      if (session?.scope !== scope) throw new Error("下書きを読み込めませんでした。");
      return session.recovery
        ? {
            preserveLocalDraft: true,
            recoveryDraftId: session.restoredRecoveryId ?? session.editorId,
          }
        : { expectedDraft: session.fingerprint };
    });
  }, [mode, scope]);

  const restoreRecovery = useCallback(
    (recovery: PurchaseDraftRecovery) => {
      const session = localDraft.current;
      if (session?.scope !== scope || session.dirty) return;
      editVersion.current += 1;
      session.editorId = crypto.randomUUID();
      session.recovery = true;
      session.restoredRecoveryId = recovery.id;
      setActiveRecoveryId(recovery.id);
      setSavedAt(new Date(recovery.savedAt));
      setSaveError("");
      restoreRef.current(recovery.draft);
    },
    [scope],
  );

  return {
    storageReady,
    hasUnsavedChanges,
    savedAt,
    saveError,
    markUnsaved,
    persistDraft,
    queued,
    prepareSubmission,
    recoveries,
    activeRecoveryId,
    restoreRecovery,
  };
}
