import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  fetchQuery,
  requestSubscription,
  useLazyLoadQuery,
  usePaginationFragment,
  useRelayEnvironment,
} from "react-relay";

import type {
  PurchaseChangesSubscription,
  PurchaseCorrectionsPaginationQuery,
  PurchaseListFragment$key,
  PurchaseAmountTarget,
  PurchasesQuery,
} from "..";
import type {
  Purchase,
  PurchaseCorrection,
  PurchaseOrigin,
  PurchaseReviewStatus,
} from "../../../shared/api";

import { isOneOf } from "../../../shared/lib";
import { purchaseChangeAffectsMembership } from "../model/purchase-subscription-refresh";
import { mapPurchaseItem } from "./map-purchase-item";
import {
  purchaseChangesSubscription,
  purchaseCorrectionsPaginationQuery,
  purchaseListFragment,
  purchasesQuery,
} from "./operations";

type Options = {
  fetchKey?: number;
  payerKind?: PurchasesQuery["variables"]["filter"]["payerKind"];
  payerMemberId?: string;
  allocationMemberId?: string;
  sourceKind?: PurchasesQuery["variables"]["filter"]["sourceKind"];
  pendingReason?: PurchasesQuery["variables"]["filter"]["pendingReason"];
  from?: string;
  to?: string;
  origin?: PurchaseOrigin;
  reviewStatus?: PurchaseReviewStatus;
  spendingScope?: "CONFIRMED" | "INCLUDING_PENDING";
  hasEvidence?: boolean;
  search?: string;
  reportingMerchant?: string;
  categoryId?: string;
  uncategorized?: boolean;
  tagId?: string;
  paymentAccountId?: string;
  poolId?: string;
  minimumAmount?: number | null;
  maximumAmount?: number | null;
  amountTarget?: PurchaseAmountTarget | null;
  loadAll?: boolean;
  highestAmountFirst?: boolean;
};

type RelayPurchaseCorrection =
  PurchaseCorrectionsPaginationQuery["response"]["purchaseCorrections"]["edges"][number]["node"];

type PurchaseCorrectionPageState = {
  corrections: PurchaseCorrection[];
  after: string | null;
  hasNextPage: boolean;
  loading: boolean;
  error: string;
};

/** Relayが返す訂正履歴を画面で使うPurchaseCorrectionへ変換する。 */
function toPurchaseCorrection(correction: RelayPurchaseCorrection) {
  const fields = {
    id: correction.id,
    amountDeltaYen: correction.amountDeltaYen,
    reason: correction.reason,
    occurredAt: correction.occurredAt,
    settlementMonth: correction.settlementMonth,
    paymentAllocations: correction.paymentAllocations.map((allocation) => ({
      paymentAccountId: allocation.paymentAccountId,
      amountYen: allocation.amountYen,
      account: allocation.account,
    })),
  };
  if (correction.__typename === "PurchaseItemCorrection" && correction.itemId !== undefined) {
    return { ...fields, __typename: "PurchaseItemCorrection", itemId: correction.itemId } as const;
  }
  if (correction.__typename === "PurchaseWideCorrection") {
    return { ...fields, __typename: "PurchaseWideCorrection" } as const;
  }
  throw new Error(`未対応の訂正型です: ${correction.__typename}`);
}

export function useHouseholdPurchases(householdId: string, first = 100, options: Options = {}) {
  const variables = useMemo(
    () => ({
      filter: {
        householdId,
        from: options.from,
        payerKind: options.payerKind,
        payerMemberId: options.payerMemberId,
        allocationMemberId: options.allocationMemberId,
        sourceKind: options.sourceKind,
        pendingReason: options.pendingReason,
        to: options.to,
        origin: options.origin,
        reviewStatus: options.reviewStatus,
        spendingScope: options.spendingScope,
        hasEvidence: options.hasEvidence,
        search: options.search,
        reportingMerchant: options.reportingMerchant,
        categoryId: options.categoryId,
        uncategorized: options.uncategorized,
        tagId: options.tagId,
        paymentAccountId: options.paymentAccountId,
        poolId: options.poolId,
        minimumAmount: options.minimumAmount,
        maximumAmount: options.maximumAmount,
        amountTarget: options.amountTarget,
        highestAmountFirst: options.highestAmountFirst,
      },
      first,
      itemMode: options.amountTarget === "ITEM",
    }),
    [
      householdId,
      first,
      options.from,
      options.to,
      options.origin,
      options.payerKind,
      options.payerMemberId,
      options.allocationMemberId,
      options.sourceKind,
      options.pendingReason,
      options.reviewStatus,
      options.spendingScope,
      options.hasEvidence,
      options.search,
      options.reportingMerchant,
      options.categoryId,
      options.uncategorized,
      options.tagId,
      options.paymentAccountId,
      options.poolId,
      options.minimumAmount,
      options.maximumAmount,
      options.amountTarget,
      options.highestAmountFirst,
    ],
  );
  const membershipFilters = useMemo(
    () => ({
      categoryId: options.categoryId,
      itemMode: variables.itemMode,
      from: options.from,
      hasEvidence: options.hasEvidence,
      maximumAmount: options.maximumAmount,
      minimumAmount: options.minimumAmount,
      origin: options.origin,
      hasLedgerFilter:
        options.payerKind != null ||
        Boolean(options.payerMemberId) ||
        Boolean(options.allocationMemberId) ||
        options.sourceKind != null ||
        options.pendingReason != null ||
        options.spendingScope != null,
      paymentAccountId: options.paymentAccountId,
      poolId: options.poolId,
      reviewStatus: options.reviewStatus,
      search: options.search,
      tagId: options.tagId,
      to: options.to,
      uncategorized: options.uncategorized,
    }),
    [
      options.categoryId,
      variables.itemMode,
      options.from,
      options.hasEvidence,
      options.maximumAmount,
      options.minimumAmount,
      options.origin,
      options.payerKind,
      options.payerMemberId,
      options.allocationMemberId,
      options.sourceKind,
      options.pendingReason,
      options.paymentAccountId,
      options.poolId,
      options.reviewStatus,
      options.spendingScope,
      options.search,
      options.tagId,
      options.to,
      options.uncategorized,
    ],
  );
  const relayEnvironment = useRelayEnvironment();
  const query = useLazyLoadQuery<PurchasesQuery>(purchasesQuery, variables, {
    fetchPolicy: "store-or-network",
    fetchKey: options.fetchKey,
  });
  const requestKey = JSON.stringify(variables);
  const activeRequestKey = useRef(requestKey);
  const refreshSequence = useRef(0);
  const { data, hasNext, isLoadingNext, loadNext, refetch } = usePaginationFragment<
    PurchasesQuery,
    PurchaseListFragment$key
  >(purchaseListFragment, query);
  const [moreErrorState, setMoreErrorState] = useState<{
    requestKey: string;
    message: string;
  } | null>(null);
  const moreError = moreErrorState?.requestKey === requestKey ? moreErrorState.message : "";
  const [refreshState, setRefreshState] = useState<{
    requestKey: string;
    pending: boolean;
    error: string;
  } | null>(null);
  const currentRefresh = refreshState?.requestKey === requestKey ? refreshState : null;
  const refreshError = currentRefresh?.error ?? "";
  const refreshing = currentRefresh?.pending ?? false;
  const displayedMoreError = moreError || refreshError;
  // 購読の停止はrefreshの成功では回復しないため、再取得のエラーとは別に保持して再接続できるようにする。
  const [subscriptionAttempt, setSubscriptionAttempt] = useState(0);
  const [subscriptionState, setSubscriptionState] = useState<{
    householdId: string;
    attempt: number;
    error: string;
  } | null>(null);
  const currentSubscriptionState =
    subscriptionState?.householdId === householdId &&
    subscriptionState.attempt === subscriptionAttempt
      ? subscriptionState
      : null;
  const subscriptionError = currentSubscriptionState?.error ?? "";
  const retrySubscription = useCallback(() => {
    setSubscriptionState(null);
    setSubscriptionAttempt((attempt) => attempt + 1);
  }, []);
  useEffect(() => {
    activeRequestKey.current = requestKey;
  }, [requestKey]);
  const [correctionPages, setCorrectionPages] = useState<
    Record<string, PurchaseCorrectionPageState>
  >({});
  const subscriptionRefreshTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const loadingCorrectionPages = useRef(new Set<string>());
  const correctionVersions = useRef(new Map<string, number>());
  const purchases: Purchase[] = data.purchases.edges.map(({ node, matchingItems }) => {
    return {
      ...node,
      origin: isOneOf(node.origin, ["AI", "MANUAL", "UNKNOWN"]) ? node.origin : "UNKNOWN",
      sourceKinds: [...node.sourceKinds],
      paymentAllocations: [...node.paymentAllocations],
      status: node.status,
      corrections: correctionPages[node.id]?.corrections ?? [],
      items: (variables.itemMode ? (matchingItems ?? []) : (node.items ?? [])).map(mapPurchaseItem),
    };
  });
  const loadCorrections = useCallback(
    async (purchaseId: string, after?: string) => {
      const requestVersion = correctionVersions.current.get(purchaseId) ?? 0;
      const requestId = `${purchaseId}:${requestVersion}:${after ?? "first"}`;
      if (loadingCorrectionPages.current.has(requestId)) return;
      loadingCorrectionPages.current.add(requestId);
      setCorrectionPages((current) => {
        const previous = current[purchaseId];
        return {
          ...current,
          [purchaseId]: {
            corrections: previous?.corrections ?? [],
            after: previous?.after ?? null,
            hasNextPage: previous?.hasNextPage ?? false,
            loading: true,
            error: "",
          },
        };
      });
      try {
        const result = await fetchQuery<PurchaseCorrectionsPaginationQuery>(
          relayEnvironment,
          purchaseCorrectionsPaginationQuery,
          { purchaseId, first: 50, after: after ?? null },
          { fetchPolicy: "network-only" },
        ).toPromise();
        if (!result) throw new Error("購入の訂正履歴を取得できませんでした");
        if ((correctionVersions.current.get(purchaseId) ?? 0) !== requestVersion) return;
        const connection = result.purchaseCorrections;
        const corrections = connection.edges.map(({ node }) => toPurchaseCorrection(node));
        setCorrectionPages((current) => {
          const previous = current[purchaseId];
          return {
            ...current,
            [purchaseId]: {
              corrections: after ? [...(previous?.corrections ?? []), ...corrections] : corrections,
              after: connection.pageInfo.endCursor ?? null,
              hasNextPage: connection.pageInfo.hasNextPage,
              loading: false,
              error: "",
            },
          };
        });
      } catch (error) {
        if ((correctionVersions.current.get(purchaseId) ?? 0) !== requestVersion) return;
        setCorrectionPages((current) => ({
          ...current,
          [purchaseId]: {
            corrections: current[purchaseId]?.corrections ?? [],
            after: current[purchaseId]?.after ?? null,
            hasNextPage: current[purchaseId]?.hasNextPage ?? false,
            loading: false,
            error: error instanceof Error ? error.message : "購入の訂正履歴を取得できませんでした",
          },
        }));
      } finally {
        loadingCorrectionPages.current.delete(requestId);
      }
    },
    [relayEnvironment],
  );
  const refresh = useCallback(() => {
    setMoreErrorState(null);
    const sequence = ++refreshSequence.current;
    setRefreshState({ requestKey, pending: true, error: "" });
    refetch(variables, {
      fetchPolicy: "network-only",
      onComplete: (error) => {
        if (activeRequestKey.current !== requestKey || refreshSequence.current !== sequence) return;
        setRefreshState(
          error
            ? {
                requestKey,
                pending: false,
                error: error.message || "購入履歴を取得できませんでした",
              }
            : null,
        );
      },
    });
  }, [refetch, requestKey, variables]);
  const scheduleRefresh = useCallback(() => {
    if (subscriptionRefreshTimer.current !== null) return;
    subscriptionRefreshTimer.current = setTimeout(() => {
      subscriptionRefreshTimer.current = null;
      refresh();
    }, 100);
  }, [refresh]);
  const loadMore = useCallback(() => {
    if (!hasNext || isLoadingNext) return;
    if (refreshError) {
      refresh();
      return;
    }
    setMoreErrorState(null);
    loadNext(first, {
      onComplete: (error) => {
        if (error && activeRequestKey.current === requestKey)
          setMoreErrorState({
            requestKey,
            message: error.message || "購入履歴を取得できませんでした",
          });
      },
    });
  }, [first, hasNext, isLoadingNext, loadNext, refresh, refreshError, requestKey]);

  const membershipFiltersRef = useRef(membershipFilters);
  const scheduleRefreshRef = useRef(scheduleRefresh);
  const syncCursorRef = useRef(data.purchases.syncCursor);
  useEffect(() => {
    membershipFiltersRef.current = membershipFilters;
    scheduleRefreshRef.current = scheduleRefresh;
    syncCursorRef.current = data.purchases.syncCursor;
  }, [data.purchases.syncCursor, membershipFilters, scheduleRefresh]);

  useEffect(() => {
    const subscription = requestSubscription<PurchaseChangesSubscription>(relayEnvironment, {
      subscription: purchaseChangesSubscription,
      variables: { householdId, after: syncCursorRef.current },
      onNext: (payload) => {
        if (!payload) return;
        const change = payload.purchaseChanges;
        if (change.kind === "CORRECTED" && change.entityKind === "PURCHASE") {
          correctionVersions.current.set(
            change.entityId,
            (correctionVersions.current.get(change.entityId) ?? 0) + 1,
          );
          setCorrectionPages((current) => {
            if (!(change.entityId in current)) return current;
            const next = { ...current };
            delete next[change.entityId];
            return next;
          });
        }
        if (purchaseChangeAffectsMembership(change, membershipFiltersRef.current)) {
          scheduleRefreshRef.current();
        }
      },
      onCompleted: () => {
        setSubscriptionState({ householdId, attempt: subscriptionAttempt, error: "" });
      },
      onError: (reason) => {
        // 購読が恒久停止したことを画面に伝えないと、一覧が古いまま気付けない。
        setSubscriptionState({
          householdId,
          attempt: subscriptionAttempt,
          error: reason instanceof Error ? reason.message : "購入履歴の更新を購読できませんでした",
        });
      },
    });
    return () => {
      subscription.dispose();
      if (subscriptionRefreshTimer.current !== null) {
        clearTimeout(subscriptionRefreshTimer.current);
        subscriptionRefreshTimer.current = null;
      }
    };
  }, [householdId, relayEnvironment, subscriptionAttempt]);

  useEffect(() => {
    if (options.loadAll && hasNext && !isLoadingNext && !displayedMoreError) {
      // Relayのページングは同期的にsetStateするため、effect直後ではなくマイクロタスクで起動する
      queueMicrotask(loadMore);
    }
  }, [displayedMoreError, hasNext, isLoadingNext, loadMore, options.loadAll]);

  return {
    purchases,
    loadingMore: isLoadingNext,
    moreError: displayedMoreError,
    refreshError,
    refreshing,
    subscriptionError,
    subscriptionNeedsReconnect: currentSubscriptionState !== null,
    retrySubscription,
    hasNextPage: hasNext,
    pageCursor: data.purchases.pageInfo.endCursor ?? null,
    totalCount: data.purchases.totalCount,
    totalItemCount: data.purchases.totalItemCount,
    correctionPages,
    loadCorrections,
    loadMore,
    refresh,
  };
}
