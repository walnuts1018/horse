import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useMemo } from "react";
import { fetchQuery, graphql } from "react-relay";

import { getRelayEnvironment, type SettlementActivityQuery } from "../../../shared/api";

const query = graphql`
  query SettlementActivityQuery(
    $householdId: ID!
    $first: Int
    $after: String
    $kinds: [SettlementActivityKind!]
    $includeCancelled: Boolean!
    $filter: SettlementActivityFilter
  ) {
    settlementActivity(
      householdId: $householdId
      first: $first
      after: $after
      kinds: $kinds
      includeCancelled: $includeCancelled
      filter: $filter
    ) {
      edges {
        node {
          id
          recordId
          revision
          editable
          fromMemberId
          toMemberId
          kind
          occurredAt
          amountYen
          fromMemberName
          toMemberName
          description
          state
          affectsSettlement
        }
      }
      pageInfo {
        endCursor
        hasNextPage
      }
    }
  }
`;

export type SettlementActivityEntry =
  SettlementActivityQuery["response"]["settlementActivity"]["edges"][number]["node"];

export type ActivityFilter =
  | ""
  | "SHARED_DEPOSIT"
  | "SETTLEMENT_TRANSFER"
  | "GIFT"
  | "LOAN"
  | "REPAYMENT";

export type ActivitySearch = {
  fromMemberId: string;
  toMemberId: string;
  start: string;
  end: string;
  amountYen: number | null;
};

export const defaultActivitySearch: ActivitySearch = {
  fromMemberId: "",
  toMemberId: "",
  start: "",
  end: "",
  amountYen: null,
};

export function activitySearchActive(search: ActivitySearch) {
  return Boolean(
    search.fromMemberId ||
    search.toMemberId ||
    search.start ||
    search.end ||
    search.amountYen !== null,
  );
}

type ActivityMode = "active" | "cancelled";

const tokyoMidnight = (day: string) => `${day}T00:00:00+09:00`;

function searchVariables(search: ActivitySearch, mode: ActivityMode) {
  return {
    fromMemberId: search.fromMemberId || undefined,
    toMemberId: search.toMemberId || undefined,
    from: search.start ? tokyoMidnight(search.start) : undefined,
    before: search.end
      ? new Date(Date.parse(tokyoMidnight(search.end)) + 86_400_000).toISOString()
      : undefined,
    amountYen: search.amountYen ?? undefined,
    ...(mode === "cancelled" && { state: "CANCELLED" as const }),
  };
}

function readActivity(
  householdId: string,
  after: string | null,
  filter: ActivityFilter,
  activitySearch: ActivitySearch,
  mode: ActivityMode,
  signal: AbortSignal,
) {
  let abort: (() => void) | undefined;
  return new Promise<SettlementActivityQuery["response"]["settlementActivity"]>(
    (resolve, reject) => {
      const subscription = fetchQuery<SettlementActivityQuery>(
        getRelayEnvironment(),
        query,
        {
          householdId,
          first: 40,
          after,
          kinds: filter ? [filter] : null,
          includeCancelled: mode === "cancelled",
          filter:
            mode === "cancelled" || activitySearchActive(activitySearch)
              ? searchVariables(activitySearch, mode)
              : null,
        },
        { fetchPolicy: "network-only" },
      ).subscribe({
        next: (result) => resolve(result.settlementActivity),
        error: reject,
        complete: () => reject(new Error("入出金履歴を取得できませんでした")),
      });
      abort = () => {
        subscription.unsubscribe();
        reject(signal.reason);
      };
      if (signal.aborted) abort();
      else signal.addEventListener("abort", abort, { once: true });
    },
  ).finally(() => {
    if (abort) signal.removeEventListener("abort", abort);
  });
}

export function useSettlementActivity(
  householdId: string,
  filter: ActivityFilter,
  search: ActivitySearch,
  mode: ActivityMode = "active",
) {
  const client = useQueryClient();
  const refresh = useCallback(() => {
    void client.invalidateQueries({ queryKey: ["settlement-activity", householdId] });
  }, [client, householdId]);
  const queryKey = useMemo(
    () => ["settlement-activity", householdId, mode, filter, search] as const,
    [householdId, mode, filter, search],
  );
  const result = useInfiniteQuery({
    queryKey,
    queryFn: ({ pageParam, signal }) =>
      readActivity(householdId, pageParam, filter, search, mode, signal),
    initialPageParam: null as string | null,
    getNextPageParam: ({ pageInfo }): string | null =>
      pageInfo.hasNextPage ? (pageInfo.endCursor ?? null) : null,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const { dataUpdatedAt, fetchNextPage, hasNextPage, isFetchingNextPage } = result;
  const loadMore = useCallback(() => {
    // 再取得中の要求は進行中の取得に合流してしまうため、監視時点の取得結果が現在も有効かを確認する。
    const current = client.getQueryState(queryKey);
    if (!hasNextPage || current?.fetchStatus !== "idle" || current.dataUpdatedAt !== dataUpdatedAt)
      return;
    void fetchNextPage({ cancelRefetch: false });
  }, [client, dataUpdatedAt, fetchNextPage, hasNextPage, queryKey]);
  return {
    entries: result.data?.pages.flatMap((page) => page.edges.map(({ node }) => node)) ?? [],
    error: result.isError,
    moreError: result.isFetchNextPageError,
    loading: result.isPending,
    loadingMore: isFetchingNextPage,
    busy: result.fetchStatus !== "idle",
    cursor: result.data?.pages.at(-1)?.pageInfo.endCursor ?? null,
    more: result.hasNextPage,
    loadMore,
    retry: () => void result.refetch(),
    refresh,
  };
}
