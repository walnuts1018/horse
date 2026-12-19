import { Link2 } from "lucide-react";
import { useEffect, useState, type SubmitEvent } from "react";
import { fetchQuery, useRelayEnvironment } from "react-relay";

import {
  accountIncomesQuery,
  accountMovementsQuery,
  statementTransferCandidatesQuery,
  useLinkStatementAccountIncomeMutation,
  useLinkStatementAccountMovementMutation,
  useLinkStatementTransferMutation,
  type AccountIncomesQuery,
  type AccountIncomesQuery$data,
  type AccountMovementsQuery,
  type AccountMovementsQuery$data,
  type StatementTransferCandidatesQuery,
  type StatementTransferCandidatesQuery$data,
} from "../../../entities/ledger";
import {
  statementRefundCorrectionsQuery,
  useCorrectPurchaseFromStatementMutation,
  useLinkStatementRefundCorrectionMutation,
  type StatementRefundCorrectionsQuery,
  type StatementRefundCorrectionsQuery$data,
} from "../../../entities/purchase";
import { type Household, type Purchase, type UnmatchedObservation } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { readObservationMatches, type ObservationMatch } from "../api/observation/matches";
import { readLinkablePurchases } from "../api/read-linkable-purchases";
import { LatestRequest } from "../model/latest-request";

type LinkMode =
  | "purchase_evidence"
  | "purchase_correction"
  | "refund_correction"
  | "transfer"
  | "account_movement"
  | "account_income";

type RefundCorrectionNode =
  StatementRefundCorrectionsQuery$data["statementRefundCorrections"]["edges"][number]["node"];
type TransferCandidateNode =
  StatementTransferCandidatesQuery$data["ledger"]["edges"][number]["node"];
type AccountMovementNode = AccountMovementsQuery$data["accountMovements"]["edges"][number]["node"];
type AccountIncomeNode = AccountIncomesQuery$data["accountIncomes"]["edges"][number]["node"];
type CandidateMode = Exclude<LinkMode, "purchase_evidence" | "purchase_correction">;
type CandidatePageInfo = { endCursor: string | null | undefined; hasNextPage: boolean };

function appendCandidates<T extends { id: string }>(
  current: T[],
  next: T[],
  after: string | undefined,
) {
  if (!after) return next;
  const existing = new Set(current.map(({ id }) => id));
  return [...current, ...next.filter(({ id }) => !existing.has(id))];
}

const LINK_MODE_OPTIONS: ReadonlyArray<{ value: LinkMode; label: string }> = [
  { value: "purchase_evidence", label: "既存購入へ証憑紐付け" },
  { value: "purchase_correction", label: "購入を明細差額で訂正" },
  { value: "refund_correction", label: "返金訂正へ紐付け" },
  { value: "transfer", label: "送金・返済へ紐付け" },
  { value: "account_movement", label: "口座移動・カード支払へ紐付け" },
  { value: "account_income", label: "外部入金へ紐付け" },
];

function isLinkMode(value: string): value is LinkMode {
  return LINK_MODE_OPTIONS.some((option) => option.value === value);
}

export function ObservationLinker({
  household,
  observation,
  onConfirmed,
  onDirtyChange,
}: {
  household: Household;
  observation: UnmatchedObservation;
  onConfirmed: () => void;
  onDirtyChange: (id: string, dirty: boolean) => void;
}) {
  const relayEnvironment = useRelayEnvironment();
  const observationId = `${observation.documentId}\u0000${observation.sourceReference}`;
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<LinkMode>("purchase_evidence");
  const [loading, setLoading] = useState(false);
  const [purchaseLoading, setPurchaseLoading] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [purchases, setPurchases] = useState<Purchase[]>([]);
  const [matches, setMatches] = useState<ObservationMatch[]>([]);
  const [purchaseSearch, setPurchaseSearch] = useState("");
  const [purchaseSearchTerm, setPurchaseSearchTerm] = useState("");
  const [purchaseAfter, setPurchaseAfter] = useState<string | null | undefined>(null);
  const [purchaseHasNextPage, setPurchaseHasNextPage] = useState(false);
  const [selectedPurchaseId, setSelectedPurchaseId] = useState("");
  const [selectedMatches, setSelectedMatches] = useState<Set<string>>(() => new Set());

  const [correctionReason, setCorrectionReason] = useState("");
  const [sourceAccountId, setSourceAccountId] = useState(() => household.accounts[0]?.id ?? "");

  const [refundCorrections, setRefundCorrections] = useState<RefundCorrectionNode[]>([]);
  const [selectedRefundCorrectionId, setSelectedRefundCorrectionId] = useState("");

  const [transferCandidates, setTransferCandidates] = useState<TransferCandidateNode[]>([]);
  const [selectedTransferId, setSelectedTransferId] = useState("");

  const [movementCandidates, setMovementCandidates] = useState<AccountMovementNode[]>([]);
  const [selectedMovementId, setSelectedMovementId] = useState("");

  const [incomeCandidates, setIncomeCandidates] = useState<AccountIncomeNode[]>([]);
  const [selectedIncomeId, setSelectedIncomeId] = useState("");
  const [candidateLoading, setCandidateLoading] = useState(false);
  const [candidatePages, setCandidatePages] = useState<
    Partial<Record<CandidateMode, CandidatePageInfo>>
  >({});
  // モード切替で複数の取得が並行するため、最新のリクエストだけを状態へ反映する。
  const [requests] = useState(() => new LatestRequest());

  const { mutate: correctPurchaseFromStatement } = useCorrectPurchaseFromStatementMutation();
  const { mutate: linkRefundCorrection } = useLinkStatementRefundCorrectionMutation();
  const { mutate: linkTransfer } = useLinkStatementTransferMutation();
  const { mutate: linkAccountMovement } = useLinkStatementAccountMovementMutation();
  const { mutate: linkAccountIncome } = useLinkStatementAccountIncomeMutation();

  useEffect(() => () => onDirtyChange(observationId, false), [observationId, onDirtyChange]);

  const discard = () => {
    requests.invalidate();
    setLoading(false);
    setCandidateLoading(false);
    setOpen(false);
    setSelectedPurchaseId("");
    setSelectedMatches(new Set());
    setCorrectionReason("");
    setSelectedRefundCorrectionId("");
    setSelectedTransferId("");
    setSelectedMovementId("");
    setSelectedIncomeId("");
    setError("");
    onDirtyChange(observationId, false);
  };

  const loadCandidatesForMode = async (targetMode: LinkMode, after?: string) => {
    const requestId = requests.begin();
    const isCurrent = () => requests.isCurrent(requestId);
    // 前の取得が残したフラグを最新リクエストが引き継がないよう、開始時に両方リセットする。
    setLoading(false);
    setCandidateLoading(false);
    if (targetMode === "purchase_evidence" || targetMode === "purchase_correction") {
      if (purchases.length > 0) return;
      setLoading(true);
      setError("");
      try {
        const [observationMatches, purchasePage] = await Promise.all([
          readObservationMatches(observation.documentId, observation.sourceReference),
          readLinkablePurchases(household.id, ""),
        ]);
        if (!isCurrent()) return;
        setMatches(observationMatches);
        setPurchases(purchasePage.purchases);
        setPurchaseSearchTerm("");
        setPurchaseAfter(purchasePage.after);
        setPurchaseHasNextPage(purchasePage.hasNextPage);
      } catch (reason) {
        if (isCurrent()) setError(errorMessage(reason));
      } finally {
        if (isCurrent()) setLoading(false);
      }
      return;
    }

    if (!after && candidatePages[targetMode]) return;
    if (after) setCandidateLoading(true);
    else setLoading(true);
    setError("");
    try {
      const variables = { householdId: household.id, first: 50, after };
      let pageInfo: CandidatePageInfo;
      if (targetMode === "refund_correction") {
        const result = await fetchQuery<StatementRefundCorrectionsQuery>(
          relayEnvironment,
          statementRefundCorrectionsQuery,
          {
            ...variables,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
          },
          { fetchPolicy: "network-only" },
        ).toPromise();
        if (!isCurrent()) return;
        if (!result) throw new Error("返金訂正候補を読み込めませんでした");
        const page = result.statementRefundCorrections;
        pageInfo = page.pageInfo;
        setRefundCorrections((current) =>
          appendCandidates(
            current,
            page.edges.map(({ node }) => node),
            after,
          ),
        );
      } else if (targetMode === "transfer") {
        const result = await fetchQuery<StatementTransferCandidatesQuery>(
          relayEnvironment,
          statementTransferCandidatesQuery,
          variables,
          { fetchPolicy: "network-only" },
        ).toPromise();
        if (!isCurrent()) return;
        if (!result) throw new Error("送金・返済候補を読み込めませんでした");
        pageInfo = result.ledger.pageInfo;
        const transfers = result.ledger.edges
          .map(({ node }) => node)
          .filter(
            (node) =>
              node.__typename === "LoanTransferLedgerEntry" ||
              node.__typename === "RepaymentTransferLedgerEntry",
          );
        setTransferCandidates((current) => appendCandidates(current, transfers, after));
      } else if (targetMode === "account_movement") {
        const result = await fetchQuery<AccountMovementsQuery>(
          relayEnvironment,
          accountMovementsQuery,
          variables,
          { fetchPolicy: "network-only" },
        ).toPromise();
        if (!isCurrent()) return;
        if (!result) throw new Error("口座移動候補を読み込めませんでした");
        const page = result.accountMovements;
        pageInfo = page.pageInfo;
        setMovementCandidates((current) =>
          appendCandidates(
            current,
            page.edges.map(({ node }) => node),
            after,
          ),
        );
      } else {
        const result = await fetchQuery<AccountIncomesQuery>(
          relayEnvironment,
          accountIncomesQuery,
          variables,
          { fetchPolicy: "network-only" },
        ).toPromise();
        if (!isCurrent()) return;
        if (!result) throw new Error("外部入金候補を読み込めませんでした");
        const page = result.accountIncomes;
        pageInfo = page.pageInfo;
        setIncomeCandidates((current) =>
          appendCandidates(
            current,
            page.edges.map(({ node }) => node),
            after,
          ),
        );
      }
      setCandidatePages((current) => ({ ...current, [targetMode]: pageInfo }));
    } catch (reason) {
      if (isCurrent()) setError(errorMessage(reason));
    } finally {
      if (isCurrent()) {
        setLoading(false);
        setCandidateLoading(false);
      }
    }
  };

  const showLinker = async () => {
    if (open) {
      discard();
      return;
    }
    setOpen(true);
    await loadCandidatesForMode(mode);
  };

  const changeMode = (nextMode: LinkMode) => {
    setMode(nextMode);
    setError("");
    void loadCandidatesForMode(nextMode);
  };

  const searchPurchases = async (search: string, after?: string | null) => {
    setPurchaseLoading(true);
    setError("");
    try {
      const page = await readLinkablePurchases(household.id, search, after);
      setPurchases((current) => {
        if (!after) return page.purchases;
        const existing = new Set(current.map(({ id }) => id));
        return [...current, ...page.purchases.filter(({ id }) => !existing.has(id))];
      });
      setPurchaseAfter(page.after);
      setPurchaseHasNextPage(page.hasNextPage);
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setPurchaseLoading(false);
    }
  };

  const submitPurchaseSearch = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const search = purchaseSearch.trim();
    setPurchaseSearchTerm(search);
    setSelectedPurchaseId("");
    onDirtyChange(observationId, selectedMatches.size > 0);
    void searchPurchases(search);
  };

  const confirm = async () => {
    setPending(true);
    setError("");
    try {
      if (mode === "purchase_evidence") {
        if (!selectedPurchaseId) return;
        const sources = [
          { documentId: observation.documentId, sourceReference: observation.sourceReference },
          ...matches
            .filter((candidate) =>
              selectedMatches.has(`${candidate.documentId}\u0000${candidate.sourceReference}`),
            )
            .map(({ documentId, sourceReference }) => ({ documentId, sourceReference })),
        ];
        const response = await fetch(
          `/purchases/${encodeURIComponent(selectedPurchaseId)}/evidence`,
          {
            method: "POST",
            credentials: "include",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ sources }),
          },
        );
        if (!response.ok)
          throw new Error(`原本を購入に紐付けできませんでした (${response.status})`);
      } else if (mode === "purchase_correction") {
        if (!selectedPurchaseId || !correctionReason.trim()) return;
        await correctPurchaseFromStatement({
          input: {
            householdId: household.id,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
            target: { purchase: { purchaseId: selectedPurchaseId } },
            reason: correctionReason.trim(),
            idempotencyKey: crypto.randomUUID(),
          },
        });
      } else if (mode === "refund_correction") {
        if (!selectedRefundCorrectionId) return;
        await linkRefundCorrection({
          input: {
            householdId: household.id,
            correctionId: selectedRefundCorrectionId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
          },
        });
      } else if (mode === "transfer") {
        if (!selectedTransferId || !sourceAccountId) return;
        await linkTransfer({
          input: {
            householdId: household.id,
            ledgerEntryId: selectedTransferId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
            sourceAccountId,
          },
        });
      } else if (mode === "account_movement") {
        if (!selectedMovementId || !sourceAccountId) return;
        await linkAccountMovement({
          input: {
            householdId: household.id,
            accountMovementId: selectedMovementId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
            sourceAccountId,
          },
        });
      } else if (mode === "account_income") {
        if (!selectedIncomeId || !sourceAccountId) return;
        await linkAccountIncome({
          input: {
            householdId: household.id,
            accountIncomeId: selectedIncomeId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
            sourceAccountId,
          },
        });
      }

      discard();
      onConfirmed();
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setPending(false);
    }
  };

  const canConfirm = (() => {
    if (pending || loading || candidateLoading) return false;
    switch (mode) {
      case "purchase_evidence":
        return Boolean(selectedPurchaseId);
      case "purchase_correction":
        return Boolean(selectedPurchaseId && correctionReason.trim());
      case "refund_correction":
        return Boolean(selectedRefundCorrectionId);
      case "transfer":
        return Boolean(selectedTransferId && sourceAccountId);
      case "account_movement":
        return Boolean(selectedMovementId && sourceAccountId);
      case "account_income":
        return Boolean(selectedIncomeId && sourceAccountId);
    }
  })();
  const nextCandidateCursor = (() => {
    if (mode === "purchase_evidence" || mode === "purchase_correction") return null;
    const page = candidatePages[mode];
    return page?.hasNextPage ? page.endCursor : null;
  })();

  return (
    <div>
      <button
        className="text-button"
        type="button"
        disabled={pending}
        onClick={() => void showLinker()}
      >
        <Link2 size={15} />
        照合・紐付け
      </button>
      {open && (
        <div className="panel">
          <label className="select-filter">
            <span>照合方法</span>
            <select
              value={mode}
              disabled={pending || loading || candidateLoading}
              onChange={(event) => {
                if (isLinkMode(event.target.value)) changeMode(event.target.value);
              }}
            >
              {LINK_MODE_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          {loading ? (
            <output>読み込み中</output>
          ) : (
            <>
              {mode === "purchase_evidence" && matches.length > 0 && (
                <fieldset>
                  <legend>照合候補</legend>
                  {matches.map((candidate) => {
                    const key = `${candidate.documentId}\u0000${candidate.sourceReference}`;
                    return (
                      <label key={key}>
                        <input
                          type="checkbox"
                          checked={selectedMatches.has(key)}
                          onChange={(event) => {
                            const next = new Set(selectedMatches);
                            if (event.target.checked) next.add(key);
                            else next.delete(key);
                            setSelectedMatches(next);
                            onDirtyChange(
                              observationId,
                              pending || selectedPurchaseId !== "" || next.size > 0,
                            );
                          }}
                        />
                        {candidate.sourceReference || candidate.documentId} · {candidate.state}
                        {candidate.reasons.length ? ` · ${candidate.reasons.join("、")}` : ""}
                      </label>
                    );
                  })}
                </fieldset>
              )}
              {(mode === "purchase_evidence" || mode === "purchase_correction") && (
                <>
                  <form className="ledger-filters" onSubmit={submitPurchaseSearch}>
                    <label className="select-filter">
                      <span>購入を検索</span>
                      <input
                        type="search"
                        value={purchaseSearch}
                        onChange={(event) => setPurchaseSearch(event.target.value)}
                        placeholder="店舗名または品目名"
                      />
                    </label>
                    <button className="button button-soft" type="submit" disabled={purchaseLoading}>
                      検索
                    </button>
                  </form>
                  <label className="select-filter">
                    <span>対象購入</span>
                    <select
                      value={selectedPurchaseId}
                      onChange={(event) => {
                        const purchaseId = event.target.value;
                        setSelectedPurchaseId(purchaseId);
                        onDirtyChange(
                          observationId,
                          pending || purchaseId !== "" || selectedMatches.size > 0,
                        );
                      }}
                    >
                      <option value="">購入を選択</option>
                      {purchases.map((purchase) => (
                        <option key={purchase.id} value={purchase.id}>
                          {purchase.occurredAt.slice(0, 10)} · {purchase.merchant} ·{" "}
                          {purchase.totalYen}円
                        </option>
                      ))}
                    </select>
                  </label>
                  {purchaseHasNextPage && (
                    <button
                      className="button button-soft"
                      type="button"
                      disabled={purchaseLoading || !purchaseAfter}
                      onClick={() => void searchPurchases(purchaseSearchTerm, purchaseAfter)}
                    >
                      {purchaseLoading ? "読み込み中" : "購入候補をさらに読み込む"}
                    </button>
                  )}
                  {mode === "purchase_correction" && (
                    <label className="select-filter">
                      <span>訂正理由</span>
                      <input
                        type="text"
                        value={correctionReason}
                        onChange={(event) => {
                          setCorrectionReason(event.target.value);
                          onDirtyChange(
                            observationId,
                            pending ||
                              Boolean(selectedPurchaseId) ||
                              event.target.value.trim() !== "",
                          );
                        }}
                        placeholder="例: カード明細との差額調整"
                      />
                    </label>
                  )}
                </>
              )}
              {mode === "refund_correction" && (
                <label className="select-filter">
                  <span>返金訂正候補</span>
                  <select
                    value={selectedRefundCorrectionId}
                    onChange={(event) => {
                      setSelectedRefundCorrectionId(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">返金訂正を選択</option>
                    {refundCorrections.map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.occurredAt.slice(0, 10)} · {item.merchant} · {item.amountYen}円
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {(mode === "transfer" ||
                mode === "account_movement" ||
                mode === "account_income") && (
                <label className="select-filter">
                  <span>明細の口座</span>
                  <select
                    value={sourceAccountId}
                    onChange={(event) => setSourceAccountId(event.target.value)}
                  >
                    <option value="">口座を選択</option>
                    {household.accounts.map((account) => (
                      <option key={account.id} value={account.id}>
                        {account.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {mode === "transfer" && (
                <label className="select-filter">
                  <span>送金・返済候補</span>
                  <select
                    value={selectedTransferId}
                    onChange={(event) => {
                      setSelectedTransferId(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">送金・返済を選択</option>
                    {transferCandidates.map((entry) => (
                      <option key={entry.id} value={entry.id}>
                        {entry.occurredAt.slice(0, 10)} · {entry.description} · {entry.amountYen}円
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {mode === "account_movement" && (
                <label className="select-filter">
                  <span>口座移動・カード支払候補</span>
                  <select
                    value={selectedMovementId}
                    onChange={(event) => {
                      setSelectedMovementId(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">口座移動を選択</option>
                    {movementCandidates.map((movement) => (
                      <option key={movement.id} value={movement.id}>
                        {movement.occurredAt.slice(0, 10)} · {movement.description || movement.kind}{" "}
                        · {movement.amountYen}円
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {mode === "account_income" && (
                <label className="select-filter">
                  <span>外部入金候補</span>
                  <select
                    value={selectedIncomeId}
                    onChange={(event) => {
                      setSelectedIncomeId(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">外部入金を選択</option>
                    {incomeCandidates.map((income) => (
                      <option key={income.id} value={income.id}>
                        {income.occurredAt.slice(0, 10)} · {income.description || "入金"} ·{" "}
                        {income.amountYen}円
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {nextCandidateCursor && (
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending || candidateLoading}
                  onClick={() => void loadCandidatesForMode(mode, nextCandidateCursor)}
                >
                  {candidateLoading ? "読み込み中" : "紐付け候補をさらに読み込む"}
                </button>
              )}
              <button
                className="button button-primary"
                type="button"
                disabled={!canConfirm}
                onClick={() => void confirm()}
              >
                {pending ? "処理中" : "確定して紐付け"}
              </button>
              <button className="text-button" type="button" disabled={pending} onClick={discard}>
                閉じる
              </button>
            </>
          )}
          {error && <InlineError message={error} />}
        </div>
      )}
    </div>
  );
}
