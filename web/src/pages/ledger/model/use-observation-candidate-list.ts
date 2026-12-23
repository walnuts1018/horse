import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import { errorMessage } from "../../../shared/lib";
import { LatestRequest } from "./latest-request";
import {
  candidateListReducer,
  emptyCandidateList,
  type CandidatePageInfo,
} from "./observation-candidate-list";

/**
 * 1つの紐付けモード分の候補一覧を管理する。
 * モードごとに独立した世代を持つため、別モードへの切替中に届いた古いレスポンスが表示を上書きしない。
 */
export function useObservationCandidateList<T extends { id: string }>({
  enabled,
  loadPage,
}: {
  enabled: boolean;
  loadPage: (after?: string) => Promise<{ items: T[]; page: CandidatePageInfo }>;
}) {
  const [state, dispatch] = useReducer(candidateListReducer<T>, undefined, emptyCandidateList<T>);
  const [requests] = useState(() => new LatestRequest());
  const loadPageRef = useRef(loadPage);
  useEffect(() => {
    loadPageRef.current = loadPage;
  });

  const load = useCallback(
    async (after?: string) => {
      const requestId = requests.begin();
      dispatch({ type: "start" });
      try {
        const page = await loadPageRef.current(after);
        if (!requests.isCurrent(requestId)) return;
        dispatch({
          type: "loaded",
          items: page.items,
          page: page.page,
          append: Boolean(after),
        });
      } catch (reason) {
        if (requests.isCurrent(requestId))
          dispatch({ type: "failed", message: errorMessage(reason) });
      }
    },
    [requests],
  );

  useEffect(() => {
    if (!enabled) {
      requests.invalidate();
      dispatch({ type: "deactivate" });
      return;
    }
    if (state.page || state.error || state.loading) return;
    void load();
  }, [enabled, load, requests, state.error, state.loading, state.page]);

  return {
    ...state,
    select: (id: string) => dispatch({ type: "select", id }),
    loadMore: () => {
      if (state.page?.endCursor) void load(state.page.endCursor);
    },
    retry: () => void load(state.page?.endCursor ?? undefined),
  };
}
