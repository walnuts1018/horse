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
  ) {
    settlementActivity(householdId: $householdId, first: $first, after: $after, kinds: $kinds) {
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

function readActivity(
  householdId: string,
  after: string | null,
  filter: ActivityFilter,
  signal: AbortSignal,
) {
  let abort: (() => void) | undefined;
  return new Promise<SettlementActivityQuery["response"]["settlementActivity"]>(
    (resolve, reject) => {
      const subscription = fetchQuery<SettlementActivityQuery>(
        getRelayEnvironment(),
        query,
        { householdId, first: 40, after, kinds: filter ? [filter] : null },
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

export function useSettlementActivity(householdId: string, filter: ActivityFilter) {
  const client = useQueryClient();
  const refresh = useCallback(() => {
    void client.invalidateQueries({ queryKey: ["settlement-activity", householdId] });
  }, [client, householdId]);
  const result = useInfiniteQuery({
    queryKey: ["settlement-activity", householdId, filter],
    queryFn: ({ pageParam, signal }) => readActivity(householdId, pageParam, filter, signal),
    initialPageParam: null as string | null,
    getNextPageParam: ({ pageInfo }): string | null =>
      pageInfo.hasNextPage ? (pageInfo.endCursor ?? null) : null,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  return {
    entries: result.data?.pages.flatMap((page) => page.edges.map(({ node }) => node)) ?? [],
    error: result.isError,
    moreError: result.isFetchNextPageError,
    loading: result.isPending,
    loadingMore: result.isFetchingNextPage,
    more: result.hasNextPage,
    loadMore: () => void result.fetchNextPage(),
    retry: () => void result.refetch(),
    refresh,
  };
}
