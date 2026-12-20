import { useEffect, useState } from "react";
import { fetchQuery, useRelayEnvironment } from "react-relay";

import type { Purchase, PurchaseByIdQuery } from "../../../shared/api";

import { mapPurchase } from "./map-purchase";
import { purchaseByIdQuery } from "./operations";

type PurchaseByIdResult = {
  householdId: string;
  purchaseId: string;
  attempt: number;
  purchase: Purchase | null;
};

export function usePurchaseById(
  householdId: string,
  purchaseId: string | null,
  refreshing: boolean,
) {
  const environment = useRelayEnvironment();
  const [result, setResult] = useState<PurchaseByIdResult>();
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!purchaseId || refreshing) return;
    const subscription = fetchQuery<PurchaseByIdQuery>(
      environment,
      purchaseByIdQuery,
      { id: purchaseId },
      { fetchPolicy: "network-only" },
    ).subscribe({
      next: ({ node }) => {
        const purchase = node?.purchase;
        setResult({
          householdId,
          purchaseId,
          attempt,
          purchase:
            purchase?.id === purchaseId && purchase.householdId === householdId
              ? mapPurchase(purchase)
              : null,
        });
      },
      error: () => setResult({ householdId, purchaseId, attempt, purchase: null }),
    });
    return () => subscription.unsubscribe();
  }, [attempt, environment, householdId, purchaseId, refreshing]);

  const current =
    result &&
    result.householdId === householdId &&
    result.purchaseId === purchaseId &&
    result.attempt === attempt
      ? result
      : undefined;
  return {
    purchase: current?.purchase ?? null,
    loading: Boolean(purchaseId && current === undefined),
    unavailable: current?.purchase === null,
    retry: () => setAttempt((value) => value + 1),
  };
}
