import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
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
  includeCancelled: boolean;
};

export const defaultActivitySearch: ActivitySearch = {
  fromMemberId: "",
  toMemberId: "",
  start: "",
  end: "",
  amountYen: null,
  includeCancelled: true,
};

export function activitySearchActive(search: ActivitySearch) {
  return Boolean(
    search.fromMemberId ||
    search.toMemberId ||
    search.start ||
    search.end ||
    search.amountYen !== null ||
    !search.includeCancelled,
  );
}

const tokyoMidnight = (day: string) => `${day}T00:00:00+09:00`;

function searchVariables(search: ActivitySearch) {
  return {
    fromMemberId: search.fromMemberId || undefined,
    toMemberId: search.toMemberId || undefined,
    from: search.start ? tokyoMidnight(search.start) : undefined,
    before: search.end
      ? new Date(Date.parse(tokyoMidnight(search.end)) + 86_400_000).toISOString()
      : undefined,
    amountYen: search.amountYen ?? undefined,
  };
}

function readActivity(
  householdId: string,
  after: string | null,
  filter: ActivityFilter,
  activitySearch: ActivitySearch,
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
          includeCancelled: activitySearch.includeCancelled,
          filter: activitySearchActive(activitySearch) ? searchVariables(activitySearch) : null,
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
) {
  const client = useQueryClient();
  const refresh = useCallback(() => {
    void client.invalidateQueries({ queryKey: ["settlement-activity", householdId] });
  }, [client, householdId]);
  const result = useInfiniteQuery({
    queryKey: ["settlement-activity", householdId, filter, search],
    queryFn: ({ pageParam, signal }) =>
      readActivity(householdId, pageParam, filter, search, signal),
    initialPageParam: null as string | null,
    getNextPageParam: ({ pageInfo }): string | null =>
      pageInfo.hasNextPage ? (pageInfo.endCursor ?? null) : null,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const { fetchNextPage, hasNextPage, isFetchingNextPage } = result;
  const loadMore = useCallback(() => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage({ cancelRefetch: false });
  }, [fetchNextPage, hasNextPage, isFetchingNextPage]);
  return {
    entries: result.data?.pages.flatMap((page) => page.edges.map(({ node }) => node)) ?? [],
    error: result.isError,
    moreError: result.isFetchNextPageError,
    loading: result.isPending,
    loadingMore: result.isFetchingNextPage,
    more: result.hasNextPage,
    loadMore,
    retry: () => void result.refetch(),
    refresh,
  };
}
