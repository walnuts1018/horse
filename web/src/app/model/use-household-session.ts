import { useCallback, useEffect, useRef, useState } from "react";

import type { AppPage } from "../app-page";

import { readHousehold, readHouseholds } from "../../entities/household";
import { ApiError, getViewer, type Household } from "../../shared/api";
import { errorMessage, toError } from "../../shared/lib";
import { chooseHousehold, readLastHousehold, rememberHousehold } from "./last-household";
import { clearOfflineDraftScope } from "./offline-draft-scope";

type Viewer = { id: string; displayName: string; email?: string };
type HouseholdSummary = { id: string; name: string };

export function useHouseholdSession({
  householdId,
  page,
  getCurrentHouseholdId,
  navigateToHouseholdPage,
}: {
  householdId: string | undefined;
  page: AppPage;
  getCurrentHouseholdId: () => string | undefined;
  navigateToHouseholdPage: (id: string, page: AppPage, replace?: boolean) => void;
}) {
  const [viewer, setViewer] = useState<Viewer | null>(null);
  const [households, setHouseholds] = useState<HouseholdSummary[]>([]);
  const [household, setHousehold] = useState<Household | null>(null);
  const [preferredHousehold, setPreferredHousehold] = useState<string>();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const sessionRequest = useRef<AbortController>(null);
  const [householdLoadErrorState, setHouseholdLoadErrorState] = useState<{
    id: string;
    message: string;
  } | null>(null);
  const householdRequestSequence = useRef(0);
  const householdRefreshSequence = useRef(0);
  const loadingHouseholdId = useRef<string | undefined>(undefined);
  const householdsRef = useRef<HouseholdSummary[]>([]);
  useEffect(() => {
    householdsRef.current = households;
  }, [households]);
  const hasRequestedHousehold = households.some((item) => item.id === householdId);
  const householdLoading = Boolean(
    householdId &&
    hasRequestedHousehold &&
    household?.id !== householdId &&
    householdLoadErrorState?.id !== householdId,
  );
  const householdLoadError =
    householdLoadErrorState && householdLoadErrorState.id === householdId
      ? householdLoadErrorState.message
      : "";
  const redirectHouseholdId =
    !loading && viewer && !householdId
      ? chooseHousehold(households, preferredHousehold)
      : undefined;
  const householdUnavailable = Boolean(householdId && !hasRequestedHousehold);

  const loadHousehold = useCallback(
    (id: string, clearError = true) => {
      const requestSequence = ++householdRequestSequence.current;
      loadingHouseholdId.current = id;
      if (clearError) setHouseholdLoadErrorState(null);
      void readHousehold(id)
        .then((data) => {
          if (householdRequestSequence.current !== requestSequence) return;
          loadingHouseholdId.current = undefined;
          setHousehold(data);
          if (viewer && getCurrentHouseholdId() === data.id) {
            setPreferredHousehold(data.id);
            rememberHousehold(viewer.id, data.id);
          }
          setHouseholds((current) =>
            current.map((item) => (item.id === data.id ? { ...item, name: data.name } : item)),
          );
          setHouseholdLoadErrorState(null);
        })
        .catch((reason: unknown) => {
          if (householdRequestSequence.current !== requestSequence) return;
          loadingHouseholdId.current = undefined;
          setHouseholdLoadErrorState({
            id,
            message: errorMessage(reason) || "家計簿を読み込めませんでした",
          });
        });
      return requestSequence;
    },
    [getCurrentHouseholdId, viewer],
  );

  const cancelHouseholdRequest = useCallback((requestSequence: number) => {
    if (householdRequestSequence.current !== requestSequence) return;
    householdRequestSequence.current++;
    loadingHouseholdId.current = undefined;
  }, []);

  const loadSession = useCallback(() => {
    sessionRequest.current?.abort();
    const request = new AbortController();
    sessionRequest.current = request;
    void Promise.all([getViewer(), readHouseholds()])
      .then(([session, householdList]) => {
        if (request.signal.aborted) return;
        setPreferredHousehold(readLastHousehold(session.id));
        setViewer(session);
        setHouseholds(householdList);
      })
      .catch((reason: unknown) => {
        if (request.signal.aborted) return;
        const err = toError(reason);
        // GraphQLのUNAUTHENTICATEDはHTTP 200で返るため、statusだけでなくcodeも見る。
        if (err instanceof ApiError && (err.status === 401 || err.code === "UNAUTHENTICATED")) {
          clearOfflineDraftScope();
        } else setError(err.message || "データを読み込めませんでした");
      })
      .finally(() => {
        if (!request.signal.aborted) setLoading(false);
      });
  }, []);

  useEffect(() => {
    loadSession();
    return () => sessionRequest.current?.abort();
  }, [loadSession]);

  const retrySession = useCallback(() => {
    setLoading(true);
    setError("");
    loadSession();
  }, [loadSession]);

  useEffect(() => {
    if (!households.length) return;
    const requestedHousehold = households.find((item) => item.id === householdId);
    if (!requestedHousehold) return;
    if (household?.id === requestedHousehold.id) return;
    if (householdLoadErrorState?.id === requestedHousehold.id) return;
    if (loadingHouseholdId.current === requestedHousehold.id) return;
    const requestSequence = loadHousehold(requestedHousehold.id, false);
    return () => cancelHouseholdRequest(requestSequence);
  }, [
    households,
    householdId,
    household?.id,
    householdLoadErrorState,
    loadHousehold,
    cancelHouseholdRequest,
  ]);

  const refreshHousehold = useCallback(
    async (id: string) => {
      if (getCurrentHouseholdId() !== id) return;
      const refreshSequence = ++householdRefreshSequence.current;
      const loadSequence = householdRequestSequence.current;
      const data = await readHousehold(id);
      if (
        getCurrentHouseholdId() === id &&
        householdRefreshSequence.current === refreshSequence &&
        householdRequestSequence.current === loadSequence
      ) {
        setHousehold(data);
        setHouseholds((current) =>
          current.map((item) => (item.id === data.id ? { ...item, name: data.name } : item)),
        );
      }
    },
    [getCurrentHouseholdId],
  );

  const updateHouseholdName = useCallback(
    (id: string, name: string) => {
      if (getCurrentHouseholdId() === id) householdRefreshSequence.current++;
      setHousehold((current) => (current?.id === id ? { ...current, name } : current));
      setHouseholds((current) =>
        current.map((item) => (item.id === id ? { ...item, name } : item)),
      );
    },
    [getCurrentHouseholdId],
  );

  const retryHousehold = useCallback(() => {
    if (householdId && hasRequestedHousehold) loadHousehold(householdId);
  }, [householdId, hasRequestedHousehold, loadHousehold]);

  const selectHousehold = useCallback(
    (id: string) => {
      if (!households.some((item) => item.id === id)) return;
      if (id === household?.id && id === householdId) return;
      if (id === householdId) {
        loadHousehold(id);
        return;
      }
      navigateToHouseholdPage(id, page);
    },
    [households, household?.id, householdId, navigateToHouseholdPage, page, loadHousehold],
  );

  const leaveHouseholdSession = useCallback(
    (leftHouseholdId: string): string | undefined => {
      householdRequestSequence.current++;
      householdRefreshSequence.current++;
      loadingHouseholdId.current = undefined;
      clearOfflineDraftScope();
      const remaining = householdsRef.current.filter((item) => item.id !== leftHouseholdId);
      householdsRef.current = remaining;
      setHouseholds(remaining);
      setHousehold((current) => (current?.id === leftHouseholdId ? null : current));
      setHouseholdLoadErrorState((current) => (current?.id === leftHouseholdId ? null : current));
      return chooseHousehold(remaining, preferredHousehold);
    },
    [preferredHousehold],
  );

  return {
    viewer,
    households,
    setHouseholds,
    household,
    redirectHouseholdId,
    householdUnavailable,
    loading,
    error,
    householdLoading,
    householdLoadError,
    refreshHousehold,
    updateHouseholdName,
    leaveHouseholdSession,
    retrySession,
    retryHousehold,
    selectHousehold,
  };
}
