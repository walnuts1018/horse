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
import { useObservationCandidateList } from "../model/use-observation-candidate-list";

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
  // 購入候補の取得はモード切替で並行するため、最新のリクエストだけを状態へ反映する。
  const [requests] = useState(() => new LatestRequest());

  const refundCandidates = useObservationCandidateList<RefundCorrectionNode>({
    enabled: open && mode === "refund_correction",
    loadPage: async (after) => {
      const result = await fetchQuery<StatementRefundCorrectionsQuery>(
        relayEnvironment,
        statementRefundCorrectionsQuery,
        {
          householdId: household.id,
          first: 50,
          after,
          sourceDocumentId: observation.documentId,
          sourceReference: observation.sourceReference,
        },
        { fetchPolicy: "network-only" },
      ).toPromise();
      if (!result) throw new Error("返金訂正候補を読み込めませんでした");
      const page = result.statementRefundCorrections;
      return { items: page.edges.map(({ node }) => node), page: page.pageInfo };
    },
  });
  const transferCandidates = useObservationCandidateList<TransferCandidateNode>({
    enabled: open && mode === "transfer",
    loadPage: async (after) => {
      const result = await fetchQuery<StatementTransferCandidatesQuery>(
        relayEnvironment,
        statementTransferCandidatesQuery,
        { householdId: household.id, first: 50, after },
        { fetchPolicy: "network-only" },
      ).toPromise();
      if (!result) throw new Error("送金・返済候補を読み込めませんでした");
      const page = result.ledger;
      return {
        items: page.edges
          .map(({ node }) => node)
          .filter(
            (node) =>
              node.__typename === "LoanTransferLedgerEntry" ||
              node.__typename === "RepaymentTransferLedgerEntry",
          ),
        page: page.pageInfo,
      };
    },
  });
  const movementCandidates = useObservationCandidateList<AccountMovementNode>({
    enabled: open && mode === "account_movement",
    loadPage: async (after) => {
      const result = await fetchQuery<AccountMovementsQuery>(
        relayEnvironment,
        accountMovementsQuery,
        { householdId: household.id, first: 50, after },
        { fetchPolicy: "network-only" },
      ).toPromise();
      if (!result) throw new Error("口座移動候補を読み込めませんでした");
      const page = result.accountMovements;
      return { items: page.edges.map(({ node }) => node), page: page.pageInfo };
    },
  });
  const incomeCandidates = useObservationCandidateList<AccountIncomeNode>({
    enabled: open && mode === "account_income",
    loadPage: async (after) => {
      const result = await fetchQuery<AccountIncomesQuery>(
        relayEnvironment,
        accountIncomesQuery,
        { householdId: household.id, first: 50, after },
        { fetchPolicy: "network-only" },
      ).toPromise();
      if (!result) throw new Error("外部入金候補を読み込めませんでした");
      const page = result.accountIncomes;
      return { items: page.edges.map(({ node }) => node), page: page.pageInfo };
    },
  });

  const { mutate: correctPurchaseFromStatement } = useCorrectPurchaseFromStatementMutation();
  const { mutate: linkRefundCorrection } = useLinkStatementRefundCorrectionMutation();
  const { mutate: linkTransfer } = useLinkStatementTransferMutation();
  const { mutate: linkAccountMovement } = useLinkStatementAccountMovementMutation();
  const { mutate: linkAccountIncome } = useLinkStatementAccountIncomeMutation();

  useEffect(() => () => onDirtyChange(observationId, false), [observationId, onDirtyChange]);

  const discard = () => {
    requests.invalidate();
    setPurchaseLoading(false);
    refundCandidates.discard();
    transferCandidates.discard();
    movementCandidates.discard();
    incomeCandidates.discard();
    setOpen(false);
    setSelectedPurchaseId("");
    setSelectedMatches(new Set());
    setCorrectionReason("");
    setError("");
    onDirtyChange(observationId, false);
  };

  const loadPurchaseCandidates = async () => {
    if (purchases.length > 0 || purchaseLoading) return;
    const requestId = requests.begin();
    const isCurrent = () => requests.isCurrent(requestId);
    setPurchaseLoading(true);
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
      if (isCurrent()) setPurchaseLoading(false);
    }
  };

  const showLinker = async () => {
    if (open) {
      discard();
      return;
    }
    setOpen(true);
    if (mode === "purchase_evidence" || mode === "purchase_correction")
      await loadPurchaseCandidates();
  };

  const changeMode = (nextMode: LinkMode) => {
    setMode(nextMode);
    setError("");
    if (nextMode === "purchase_evidence" || nextMode === "purchase_correction")
      void loadPurchaseCandidates();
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
        if (!refundCandidates.selectedId) return;
        await linkRefundCorrection({
          input: {
            householdId: household.id,
            correctionId: refundCandidates.selectedId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
          },
        });
      } else if (mode === "transfer") {
        if (!transferCandidates.selectedId || !sourceAccountId) return;
        await linkTransfer({
          input: {
            householdId: household.id,
            ledgerEntryId: transferCandidates.selectedId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
            sourceAccountId,
          },
        });
      } else if (mode === "account_movement") {
        if (!movementCandidates.selectedId || !sourceAccountId) return;
        await linkAccountMovement({
          input: {
            householdId: household.id,
            accountMovementId: movementCandidates.selectedId,
            sourceDocumentId: observation.documentId,
            sourceReference: observation.sourceReference,
            sourceAccountId,
          },
        });
      } else if (mode === "account_income") {
        if (!incomeCandidates.selectedId || !sourceAccountId) return;
        await linkAccountIncome({
          input: {
            householdId: household.id,
            accountIncomeId: incomeCandidates.selectedId,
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

  const activeCandidatePage =
    mode === "refund_correction"
      ? refundCandidates.page
      : mode === "transfer"
        ? transferCandidates.page
        : mode === "account_movement"
          ? movementCandidates.page
          : mode === "account_income"
            ? incomeCandidates.page
            : undefined;
  const activeCandidateError =
    mode === "refund_correction"
      ? refundCandidates.error
      : mode === "transfer"
        ? transferCandidates.error
        : mode === "account_movement"
          ? movementCandidates.error
          : mode === "account_income"
            ? incomeCandidates.error
            : "";
  const candidateLoading =
    mode === "refund_correction"
      ? refundCandidates.loading
      : mode === "transfer"
        ? transferCandidates.loading
        : mode === "account_movement"
          ? movementCandidates.loading
          : mode === "account_income"
            ? incomeCandidates.loading
            : false;
  const loading = purchaseLoading;
  const showLoading = loading || (candidateLoading && !activeCandidatePage);
  const canConfirm = (() => {
    if (pending || loading || candidateLoading) return false;
    switch (mode) {
      case "purchase_evidence":
        return Boolean(selectedPurchaseId);
      case "purchase_correction":
        return Boolean(selectedPurchaseId && correctionReason.trim());
      case "refund_correction":
        return Boolean(refundCandidates.selectedId);
      case "transfer":
        return Boolean(transferCandidates.selectedId && sourceAccountId);
      case "account_movement":
        return Boolean(movementCandidates.selectedId && sourceAccountId);
      case "account_income":
        return Boolean(incomeCandidates.selectedId && sourceAccountId);
    }
  })();
  const nextCandidateCursor = activeCandidatePage?.hasNextPage
    ? activeCandidatePage.endCursor
    : null;
  const loadMoreCandidates = () => {
    if (mode === "refund_correction") refundCandidates.loadMore();
    else if (mode === "transfer") transferCandidates.loadMore();
    else if (mode === "account_movement") movementCandidates.loadMore();
    else if (mode === "account_income") incomeCandidates.loadMore();
  };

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
          {showLoading ? (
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
                    value={refundCandidates.selectedId}
                    onChange={(event) => {
                      refundCandidates.select(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">返金訂正を選択</option>
                    {refundCandidates.items.map((item) => (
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
                    value={transferCandidates.selectedId}
                    onChange={(event) => {
                      transferCandidates.select(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">送金・返済を選択</option>
                    {transferCandidates.items.map((entry) => (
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
                    value={movementCandidates.selectedId}
                    onChange={(event) => {
                      movementCandidates.select(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">口座移動を選択</option>
                    {movementCandidates.items.map((movement) => (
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
                    value={incomeCandidates.selectedId}
                    onChange={(event) => {
                      incomeCandidates.select(event.target.value);
                      onDirtyChange(observationId, Boolean(event.target.value));
                    }}
                  >
                    <option value="">外部入金を選択</option>
                    {incomeCandidates.items.map((income) => (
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
                  onClick={loadMoreCandidates}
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
          {(error || activeCandidateError) && (
            <InlineError message={error || activeCandidateError} />
          )}
        </div>
      )}
    </div>
  );
}
