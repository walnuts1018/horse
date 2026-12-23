import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link2 } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { fetchQuery, useRelayEnvironment } from "react-relay";

import type { Household, UnmatchedObservation } from "../../../shared/api";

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
  purchaseOccurredAtLabel,
  readLinkablePurchases,
  statementRefundCorrectionsQuery,
  useCorrectPurchaseFromStatementMutation,
  useLinkStatementRefundCorrectionMutation,
  type StatementRefundCorrectionsQuery,
  type StatementRefundCorrectionsQuery$data,
} from "../../../entities/purchase";
import {
  errorMessage,
  formatRecordedAmountYen,
  formatRecordedDate,
  formatTokyoDate,
  formatYen,
} from "../../../shared/lib";
import { InlineError, useConfirm } from "../../../shared/ui";
import { readObservationMatches } from "../api/observation/matches";
import { useObservationCandidateList } from "../model/use-observation-candidate-list";
import { LedgerEditSurface } from "./ledger-edit-surface";

import styles from "./observation-linker.module.css";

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
  { value: "purchase_evidence", label: "会計に添付" },
  { value: "purchase_correction", label: "会計を明細差額で訂正" },
  { value: "refund_correction", label: "返金訂正へ紐付け" },
  { value: "transfer", label: "送金・返済へ紐付け" },
  { value: "account_movement", label: "口座移動・カード支払へ紐付け" },
  { value: "account_income", label: "外部入金へ紐付け" },
];

function isLinkMode(value: string): value is LinkMode {
  return LINK_MODE_OPTIONS.some((option) => option.value === value);
}

type ObservationLinkerProps = {
  household: Household;
  observation: UnmatchedObservation;
  onConfirmed: () => void;
  onDirtyChange: (id: string, dirty: boolean) => void;
};

export function ObservationLinker(props: ObservationLinkerProps) {
  const [editing, setEditing] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button className="text-button" type="button" ref={trigger} onClick={() => setEditing(true)}>
        <Link2 size={15} aria-hidden />
        照合・紐付け
      </button>
      {editing && (
        <ObservationLinkDialog
          {...props}
          finalFocus={() => trigger.current}
          onClosed={() => setEditing(false)}
        />
      )}
    </>
  );
}

const matchStateLabels: Record<string, string> = {
  POSSIBLE: "一致候補",
  DUPLICATE: "重複候補",
  CONFLICT: "相違あり",
};

type CandidateOption = { id: string; label: string };

function CandidateSelect({
  label,
  placeholder,
  value,
  options,
  onChange,
}: {
  label: string;
  placeholder: string;
  value: string;
  options: CandidateOption[];
  onChange: (value: string) => void;
}) {
  return (
    <label className={styles.field}>
      <span>{label}</span>
      <select value={value} onChange={(event) => onChange(event.target.value)}>
        <option value="">{placeholder}</option>
        {options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.label}
          </option>
        ))}
      </select>
    </label>
  );
}

function ObservationLinkDialog({
  household,
  observation,
  onConfirmed,
  onDirtyChange,
  finalFocus,
  onClosed,
}: ObservationLinkerProps & {
  finalFocus: () => HTMLElement | null;
  onClosed: () => void;
}) {
  const relayEnvironment = useRelayEnvironment();
  const askToDiscard = useConfirm();
  const observationId = `${observation.documentId}\u0000${observation.sourceReference}`;
  const [open, setOpen] = useState(true);
  const [mode, setMode] = useState<LinkMode>("purchase_evidence");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [purchaseSearch, setPurchaseSearch] = useState("");
  const [purchaseSearchTerm, setPurchaseSearchTerm] = useState("");
  const [selectedPurchaseId, setSelectedPurchaseId] = useState("");
  const [selectedMatches, setSelectedMatches] = useState<Set<string>>(() => new Set());
  const [correctionReason, setCorrectionReason] = useState("");
  const defaultAccountId = household.accounts.length === 1 ? (household.accounts[0]?.id ?? "") : "";
  const [sourceAccountId, setSourceAccountId] = useState(defaultAccountId);
  const [showConfirmHint, setShowConfirmHint] = useState(false);
  const saving = useRef(false);
  const confirmingDiscard = useRef(false);
  const wasLinked = useRef(false);
  const composing = useRef(false);
  const confirmHintId = useId();
  const purchaseMode = mode === "purchase_evidence" || mode === "purchase_correction";
  const needsAccount =
    mode === "transfer" || mode === "account_movement" || mode === "account_income";
  const purchaseQuery = useInfiniteQuery({
    queryKey: ["statement-link-purchases", household.id, purchaseSearchTerm],
    queryFn: ({ pageParam }) =>
      readLinkablePurchases(household.id, purchaseSearchTerm, pageParam, 25),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => (page.hasNextPage ? (page.after ?? undefined) : undefined),
    enabled: open && purchaseMode,
    retry: false,
    refetchOnWindowFocus: false,
    gcTime: 0,
  });
  const matchQuery = useQuery({
    queryKey: ["statement-link-matches", observation.documentId, observation.sourceReference],
    queryFn: () => readObservationMatches(observation.documentId, observation.sourceReference),
    enabled: open && mode === "purchase_evidence",
    retry: false,
    refetchOnWindowFocus: false,
    gcTime: 0,
  });
  const purchases = [
    ...new Map(
      purchaseQuery.data?.pages.flatMap((page) =>
        page.purchases.map((purchase) => [purchase.id, purchase]),
      ),
    ).values(),
  ];
  const selectedPurchase = purchases.find((purchase) => purchase.id === selectedPurchaseId);
  const matches = matchQuery.data ?? [];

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

  const draft = {
    purchase: selectedPurchaseId,
    matches: selectedMatches.size,
    reason: correctionReason.trim(),
    refund: refundCandidates.selectedId,
    transfer: transferCandidates.selectedId,
    movement: movementCandidates.selectedId,
    income: incomeCandidates.selectedId,
    accountChanged: sourceAccountId !== defaultAccountId,
  };
  const dirty = Object.values(draft).some(Boolean);
  const reportDirty = (change: Partial<typeof draft>) =>
    onDirtyChange(observationId, Object.values({ ...draft, ...change }).some(Boolean));

  useEffect(() => () => onDirtyChange(observationId, false), [observationId, onDirtyChange]);

  const requestClose = async () => {
    if (saving.current || confirmingDiscard.current) return;
    if (dirty) {
      confirmingDiscard.current = true;
      try {
        if (
          !(await askToDiscard({
            title: "編集中の紐付けを破棄しますか？",
            confirmLabel: "破棄する",
            cancelLabel: "編集を続ける",
            tone: "danger",
          }))
        )
          return;
      } finally {
        confirmingDiscard.current = false;
      }
    }
    onDirtyChange(observationId, false);
    setOpen(false);
  };

  const changeMode = (nextMode: LinkMode) => {
    setMode(nextMode);
    setError("");
    setShowConfirmHint(false);
  };

  const confirm = async () => {
    if (saving.current || disabledReason) return;
    saving.current = true;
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
          throw new Error(`ファイルを購入に紐付けできませんでした (${response.status})`);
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
      } else {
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

      wasLinked.current = true;
      onDirtyChange(observationId, false);
      setOpen(false);
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      saving.current = false;
      setPending(false);
    }
  };

  const activeCandidates =
    mode === "refund_correction"
      ? refundCandidates
      : mode === "transfer"
        ? transferCandidates
        : mode === "account_movement"
          ? movementCandidates
          : purchaseMode
            ? undefined
            : incomeCandidates;
  const purchaseLoading = purchaseMode && purchaseQuery.isFetching;
  const candidateLoading = activeCandidates?.loading ?? false;
  const candidateSelection = purchaseMode ? selectedPurchase : activeCandidates?.selectedId;
  const disabledReason = pending
    ? "紐付け中…"
    : purchaseLoading || candidateLoading
      ? "候補を読み込み中…"
      : needsAccount && !sourceAccountId
        ? household.accounts.length
          ? "明細の口座を選んでください。"
          : "紐付けに使える口座がありません。"
        : !candidateSelection
          ? "紐付け先を選んでください。"
          : mode === "purchase_correction" && !correctionReason.trim()
            ? "訂正理由を入力してください。"
            : "";

  return (
    <LedgerEditSurface
      title="明細を紐付け"
      open={open}
      busy={pending}
      dirty={dirty}
      finalFocus={finalFocus}
      requestClose={requestClose}
      onClosed={() => {
        onClosed();
        if (wasLinked.current) onConfirmed();
      }}
    >
      <div className={styles.summary}>
        <div>
          <strong>{observation.merchant || "店名なし"}</strong>
          {(observation.occurredAt || observation.occurredOn) && (
            <time dateTime={observation.occurredAt ?? observation.occurredOn ?? undefined}>
              {formatRecordedDate(observation.occurredAt, observation.occurredOn)}
            </time>
          )}
        </div>
        <b>{formatRecordedAmountYen(observation.reportedAmountYen)}</b>
      </div>
      <fieldset className={styles.fields} disabled={pending} aria-label="紐付け内容">
        <label className={styles.field}>
          <span>照合方法</span>
          <select
            value={mode}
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
        {purchaseMode && (
          <>
            <form
              className={styles.search}
              onSubmit={(event) => {
                event.preventDefault();
                if (composing.current || saving.current) return;
                const search = purchaseSearch.trim();
                setError("");
                if (search !== purchaseSearchTerm) {
                  setPurchaseSearchTerm(search);
                  setSelectedPurchaseId("");
                  reportDirty({ purchase: "" });
                } else if (purchaseQuery.isError) {
                  void purchaseQuery.refetch();
                }
              }}
            >
              <label className={styles.field}>
                <span>会計を検索</span>
                <input
                  type="search"
                  value={purchaseSearch}
                  onChange={(event) => setPurchaseSearch(event.target.value)}
                  onCompositionStart={() => {
                    composing.current = true;
                  }}
                  onCompositionEnd={() => {
                    composing.current = false;
                  }}
                  onKeyDown={(event) => {
                    if (
                      event.key === "Enter" &&
                      (event.nativeEvent.isComposing || composing.current)
                    )
                      event.preventDefault();
                  }}
                  placeholder="店名または品目名"
                />
              </label>
              <button className="button button-soft" type="submit">
                検索
              </button>
            </form>
            <CandidateSelect
              label="紐付け先の会計"
              placeholder="会計を選択"
              value={selectedPurchaseId}
              options={purchases.map((purchase) => ({
                id: purchase.id,
                label: [
                  purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision),
                  purchase.merchant || purchase.items[0]?.name || "店名なし",
                  formatYen(purchase.totalYen),
                ].join(" · "),
              }))}
              onChange={(purchase) => {
                setSelectedPurchaseId(purchase);
                reportDirty({ purchase });
              }}
            />
            {purchaseQuery.isFetching && <output>会計を読み込み中…</output>}
            {!purchaseQuery.isFetching && !purchaseQuery.isError && purchases.length === 0 && (
              <p className={styles.hint}>該当する会計はありません。</p>
            )}
            {purchaseQuery.isError && <InlineError message={errorMessage(purchaseQuery.error)} />}
            {purchaseQuery.hasNextPage && (
              <button
                className={`text-button ${styles.more}`}
                type="button"
                disabled={purchaseQuery.isFetching}
                onClick={() => void purchaseQuery.fetchNextPage()}
              >
                {purchaseQuery.isFetchNextPageError ? "再試行" : "会計をさらに表示"}
              </button>
            )}
            {purchaseQuery.isError && !purchaseQuery.data && (
              <button
                className={`text-button ${styles.more}`}
                type="button"
                onClick={() => void purchaseQuery.refetch()}
              >
                再試行
              </button>
            )}
            {mode === "purchase_correction" && (
              <label className={styles.field}>
                <span>訂正理由</span>
                <input
                  type="text"
                  value={correctionReason}
                  onChange={(event) => {
                    setCorrectionReason(event.target.value);
                    reportDirty({ reason: event.target.value.trim() });
                  }}
                  placeholder="例: カード明細との差額"
                />
              </label>
            )}
            {mode === "purchase_evidence" && matches.length > 0 && (
              <details className={styles.matches}>
                <summary>
                  添付候補 {matches.length}件
                  {selectedMatches.size > 0 && `(${selectedMatches.size}件選択)`}
                </summary>
                <fieldset className={styles.matchChoices} aria-label="一緒に添付する明細">
                  {matches.map((candidate, index) => {
                    const key = `${candidate.documentId}\u0000${candidate.sourceReference}`;
                    return (
                      <div key={key} className={styles.match}>
                        <label>
                          <input
                            type="checkbox"
                            checked={selectedMatches.has(key)}
                            onChange={(event) => {
                              const next = new Set(selectedMatches);
                              if (event.target.checked) next.add(key);
                              else next.delete(key);
                              setSelectedMatches(next);
                              reportDirty({ matches: next.size });
                            }}
                          />
                          <span>
                            候補{index + 1} · {matchStateLabels[candidate.state] ?? "要確認"}
                            {candidate.reasons.length > 0 && (
                              <small>{candidate.reasons.join("、")}</small>
                            )}
                          </span>
                        </label>
                        <a
                          className="text-button"
                          href={`/documents/${encodeURIComponent(candidate.documentId)}/content`}
                          aria-label={`候補${index + 1}の添付を別タブで開く`}
                          target="_blank"
                          rel="noreferrer"
                        >
                          添付を開く
                        </a>
                      </div>
                    );
                  })}
                </fieldset>
              </details>
            )}
            {mode === "purchase_evidence" && matchQuery.isError && (
              <InlineError message="一緒に添付する明細の候補を取得できませんでした。" />
            )}
          </>
        )}
        {needsAccount && (
          <CandidateSelect
            label="明細の口座"
            placeholder="口座を選択"
            value={sourceAccountId}
            options={household.accounts.map(({ id, name }) => ({ id, label: name }))}
            onChange={(accountId) => {
              setSourceAccountId(accountId);
              reportDirty({ accountChanged: accountId !== defaultAccountId });
            }}
          />
        )}
        {mode === "refund_correction" && (
          <CandidateSelect
            label="返金訂正"
            placeholder="返金訂正を選択"
            value={refundCandidates.selectedId}
            options={refundCandidates.items.map((item) => ({
              id: item.id,
              label: [
                formatTokyoDate(item.occurredAt),
                item.merchant,
                formatYen(item.amountYen),
              ].join(" · "),
            }))}
            onChange={(id) => {
              refundCandidates.select(id);
              reportDirty({ refund: id });
            }}
          />
        )}
        {mode === "transfer" && (
          <CandidateSelect
            label="送金・返済"
            placeholder="送金・返済を選択"
            value={transferCandidates.selectedId}
            options={transferCandidates.items.map((entry) => ({
              id: entry.id,
              label: [
                formatTokyoDate(entry.occurredAt),
                entry.description,
                formatYen(entry.amountYen),
              ].join(" · "),
            }))}
            onChange={(id) => {
              transferCandidates.select(id);
              reportDirty({ transfer: id });
            }}
          />
        )}
        {mode === "account_movement" && (
          <CandidateSelect
            label="口座移動・カード支払い"
            placeholder="口座移動を選択"
            value={movementCandidates.selectedId}
            options={movementCandidates.items.map((movement) => ({
              id: movement.id,
              label: [
                formatTokyoDate(movement.occurredAt),
                movement.description || "口座移動",
                formatYen(movement.amountYen),
              ].join(" · "),
            }))}
            onChange={(id) => {
              movementCandidates.select(id);
              reportDirty({ movement: id });
            }}
          />
        )}
        {mode === "account_income" && (
          <CandidateSelect
            label="外部入金"
            placeholder="外部入金を選択"
            value={incomeCandidates.selectedId}
            options={incomeCandidates.items.map((income) => ({
              id: income.id,
              label: [
                formatTokyoDate(income.occurredAt),
                income.description || "入金",
                formatYen(income.amountYen),
              ].join(" · "),
            }))}
            onChange={(id) => {
              incomeCandidates.select(id);
              reportDirty({ income: id });
            }}
          />
        )}
        {candidateLoading && <output>候補を読み込み中…</output>}
        {activeCandidates?.error && (
          <>
            <InlineError message={activeCandidates.error} />
            <button
              className={`text-button ${styles.more}`}
              type="button"
              onClick={activeCandidates.retry}
            >
              再試行
            </button>
          </>
        )}
        {!activeCandidates?.error &&
          activeCandidates?.page?.hasNextPage &&
          activeCandidates.page.endCursor && (
            <button
              className={`text-button ${styles.more}`}
              type="button"
              disabled={candidateLoading}
              onClick={activeCandidates.loadMore}
            >
              候補をさらに表示
            </button>
          )}
        {activeCandidates &&
          !candidateLoading &&
          !activeCandidates.error &&
          !activeCandidates.page?.hasNextPage &&
          activeCandidates.items.length === 0 && <p className={styles.hint}>候補はありません。</p>}
      </fieldset>
      {error && <InlineError message={error} />}
      <div className={styles.actions}>
        {disabledReason && (
          <span
            className={showConfirmHint ? styles.hint : "sr-only"}
            id={confirmHintId}
            aria-live="polite"
          >
            {disabledReason}
          </span>
        )}
        <button
          className="button button-primary"
          type="button"
          disabled={pending}
          aria-disabled={Boolean(disabledReason)}
          aria-describedby={disabledReason ? confirmHintId : undefined}
          onClick={() => {
            if (disabledReason) setShowConfirmHint(true);
            else void confirm();
          }}
        >
          {pending ? "紐付け中…" : "紐付ける"}
        </button>
      </div>
    </LedgerEditSurface>
  );
}
