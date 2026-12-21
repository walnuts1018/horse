import { useEffect, useState } from "react";

import type { PurchaseEvidenceMemo, PurchaseEvidenceRationale } from "../../../shared/api";

import { errorMessage } from "../../../shared/lib";
import { readPurchaseEvidence, type PurchaseEvidence } from "../api/purchase-evidence";

type PurchaseEvidenceResult = {
  requestKey: string;
  evidence: PurchaseEvidence[];
  error: string;
};

export function usePurchaseEvidence(
  purchaseId: string | null,
  refreshing: boolean,
  hasEvidence: boolean | undefined,
) {
  const [attempt, setAttempt] = useState(0);
  const requestKey = JSON.stringify([purchaseId, hasEvidence, attempt]);
  const [result, setResult] = useState<PurchaseEvidenceResult>(() => ({
    requestKey,
    evidence: [],
    error: "",
  }));

  useEffect(() => {
    if (!purchaseId || refreshing) return;
    const controller = new AbortController();
    void readPurchaseEvidence(purchaseId, controller.signal)
      .then((evidence) => {
        if (!controller.signal.aborted) setResult({ requestKey, evidence, error: "" });
      })
      .catch((reason) => {
        if (!controller.signal.aborted)
          setResult({ requestKey, evidence: [], error: errorMessage(reason) });
      });
    return () => controller.abort();
  }, [purchaseId, refreshing, requestKey]);

  const isCurrent = result.requestKey === requestKey;
  const evidence = isCurrent ? result.evidence : [];
  const error = isCurrent ? result.error : "";
  const updateMemo = (documentId: string, memo: PurchaseEvidenceMemo) => {
    setResult((current) =>
      current.requestKey === requestKey
        ? {
            ...current,
            evidence: current.evidence.map((entry) =>
              entry.documentId === documentId ? { ...entry, memo } : entry,
            ),
          }
        : current,
    );
  };
  const updateRationale = (linkId: string, rationale: PurchaseEvidenceRationale) => {
    setResult((current) =>
      current.requestKey === requestKey
        ? {
            ...current,
            evidence: current.evidence.map((entry) =>
              entry.linkId === linkId ? { ...entry, rationale } : entry,
            ),
          }
        : current,
    );
  };
  return {
    evidence,
    error,
    updateMemo,
    updateRationale,
    retry: () => setAttempt((value) => value + 1),
  };
}
