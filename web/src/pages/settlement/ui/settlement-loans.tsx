import { Dialog } from "@base-ui/react/dialog";
import { X } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import {
  makeIdempotencyKey,
  MutationUserError,
  type Household,
  type LoanBalance,
} from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { readLoanBalances } from "../api/read-settlement";
import { recordSettlementRepayment } from "../api/settlement-mutations";
import {
  clearTransferIntent,
  getTransferIntent,
  saveTransferIntent,
  type TransferIntent,
  type SettlementIntentScope,
} from "../model/pending-ledger-mutations";
import {
  formatSettlementYen as yen,
  normalizeSettlementYen,
  parseSettlementYen,
} from "../model/settlement-view";

const currentTimestamp = () => new Date().toISOString();

export function SettlementLoans({
  household,
  intentScope,
  refreshSignal,
  pending: settlementPending,
  recordLoanBlocked,
  canManageRepayments,
  onRecordLoan,
  onPendingIntentChange,
  onRecorded,
  onUnsavedChanges,
}: {
  household: Household;
  intentScope: SettlementIntentScope;
  refreshSignal: number;
  pending: boolean;
  recordLoanBlocked: string;
  canManageRepayments: boolean;
  onRecordLoan: () => void;
  onPendingIntentChange: (pending: boolean) => void;
  onRecorded: () => void;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const [loans, setLoans] = useState<LoanBalance[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [hasNextPage, setHasNextPage] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [error, setError] = useState("");
  const [success, setSuccess] = useState("");
  const [selectedLoanId, setSelectedLoanId] = useState("");
  const [amount, setAmount] = useState("");
  const [description, setDescription] = useState("");
  const [paymentAccountId, setPaymentAccountId] = useState("");
  const [repaymentAccountsOpen, setRepaymentAccountsOpen] = useState(false);
  const [destinationAccountId, setDestinationAccountId] = useState("");
  const [pendingIntent, setPendingIntent] = useState<TransferIntent | null>(null);
  const [pending, setPending] = useState(false);
  const [hasUnsavedForm, setHasUnsavedForm] = useState(false);
  const [repaymentOpen, setRepaymentOpen] = useState(false);
  const request = useRef(0);
  const repaymentAmount = useRef<HTMLInputElement>(null);
  const repaymentTrigger = useRef<HTMLButtonElement>(null);
  const repaymentFallback = useRef<HTMLHeadingElement>(null);
  const openLoans = loans.filter((loan) => loan.balanceYen > 0);
  const selectedLoan = openLoans.find((loan) => loan.id === selectedLoanId);
  const parsedAmount = parseSettlementYen(amount) ?? 0;
  const invalidAmount =
    parsedAmount < 1 || (selectedLoan !== undefined && parsedAmount > selectedLoan.balanceYen);

  const load = useCallback(async () => {
    const requestedRefreshSignal = refreshSignal;
    const currentRequest = ++request.current;
    setLoading(true);
    setLoadError("");
    setLoans([]);
    setCursor(null);
    setHasNextPage(false);
    setLoadingMore(false);
    try {
      const result = await readLoanBalances(household.id, { first: 50 });
      if (currentRequest !== request.current || requestedRefreshSignal !== refreshSignal) return;
      setLoans(result.loans);
      setCursor(result.endCursor);
      setHasNextPage(result.hasNextPage);
    } catch (reason) {
      if (currentRequest === request.current) setLoadError(errorMessage(reason));
    } finally {
      if (currentRequest === request.current) setLoading(false);
    }
  }, [household.id, refreshSignal]);

  const loadMore = async () => {
    if (!cursor || loadingMore) return;
    const currentRequest = request.current;
    setLoadingMore(true);
    setLoadError("");
    try {
      const result = await readLoanBalances(household.id, { after: cursor, first: 50 });
      if (currentRequest !== request.current) return;
      setLoans((current) => [...current, ...result.loans]);
      setCursor(result.endCursor);
      setHasNextPage(result.hasNextPage);
    } catch (reason) {
      if (currentRequest === request.current) setLoadError(errorMessage(reason));
    } finally {
      if (currentRequest === request.current) setLoadingMore(false);
    }
  };

  useEffect(() => {
    //読取の開始時に行う同期setStateはeffect直後ではなくマイクロタスクで走らせる
    queueMicrotask(() => void load());
    return () => {
      request.current += 1;
    };
  }, [load]);

  useEffect(() => {
    let active = true;
    queueMicrotask(() => {
      if (!active) return;
      let intent: TransferIntent | null;
      try {
        intent = getTransferIntent(intentScope);
      } catch (reason) {
        setError(errorMessage(reason));
        return;
      }
      if (intent?.input.kind === "REPAYMENT") {
        setPendingIntent(intent);
        onPendingIntentChange(true);
        setSelectedLoanId(intent.input.loanId);
        setAmount(String(intent.input.amountYen));
        setDescription(intent.input.description);
        setPaymentAccountId(intent.input.paymentAccountId ?? "");
        setDestinationAccountId(intent.input.destinationAccountId ?? "");
        setRepaymentAccountsOpen(
          Boolean(intent.input.paymentAccountId || intent.input.destinationAccountId),
        );
        setHasUnsavedForm(false);
      } else {
        setPendingIntent(null);
        onPendingIntentChange(false);
        setSelectedLoanId("");
        setAmount("");
        setDescription("");
        setPaymentAccountId("");
        setDestinationAccountId("");
      }
    });
    return () => {
      active = false;
    };
  }, [intentScope, onPendingIntentChange]);

  useEffect(() => {
    //未保存状態の親への通知はeffect直後ではなくマイクロタスクで行う
    queueMicrotask(() => onUnsavedChanges(hasUnsavedForm));
    return () => onUnsavedChanges(false);
  }, [hasUnsavedForm, onUnsavedChanges]);

  const changeLoan = (loan: LoanBalance) => {
    setSelectedLoanId(loan.id);
    setAmount("");
    setDescription("");
    setError("");
    setSuccess("");
    setHasUnsavedForm(true);
  };

  const saveRepayment = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    setPending(true);
    setError("");
    setSuccess("");
    let submittedKey: string | undefined;
    try {
      const existingIntent = getTransferIntent(intentScope);
      if (existingIntent && existingIntent.input.kind !== "REPAYMENT") {
        throw new Error("保存待ちの送金を先に完了してください");
      }
      if (!existingIntent && (!selectedLoan || invalidAmount)) return;
      const idempotencyKey = makeIdempotencyKey();
      const intent =
        existingIntent?.input.kind === "REPAYMENT"
          ? existingIntent
          : {
              idempotencyKey,
              input: {
                householdId: household.id,
                fromMemberId: selectedLoan!.borrowerMemberId,
                toMemberId: selectedLoan!.lenderMemberId,
                paymentAccountId: paymentAccountId || null,
                destinationAccountId: destinationAccountId || null,
                amountYen: parsedAmount,
                occurredAt: currentTimestamp(),
                description: description.trim() || "貸付の返済",
                idempotencyKey,
                kind: "REPAYMENT" as const,
                loanId: selectedLoan!.id,
              },
            };
      saveTransferIntent(intentScope, intent);
      setPendingIntent(intent);
      onPendingIntentChange(true);
      const input = intent.input;
      if (input.kind !== "REPAYMENT") throw new Error("返済情報が不正です");
      submittedKey = intent.idempotencyKey;
      await recordSettlementRepayment({
        householdId: input.householdId,
        fromMemberId: input.fromMemberId,
        toMemberId: input.toMemberId,
        paymentAccountId: input.paymentAccountId,
        destinationAccountId: input.destinationAccountId,
        amountYen: input.amountYen,
        occurredAt: input.occurredAt,
        description: input.description,
        idempotencyKey: input.idempotencyKey,
        loanId: input.loanId,
      });
      clearTransferIntent(intentScope, submittedKey);
      setPendingIntent(null);
      onPendingIntentChange(false);
      setAmount("");
      setDescription("");
      setPaymentAccountId("");
      setDestinationAccountId("");
      setSelectedLoanId("");
      setHasUnsavedForm(false);
      setSuccess("返済を記録しました");
      setRepaymentOpen(false);
      await load();
      onRecorded();
    } catch (reason) {
      if (submittedKey && reason instanceof MutationUserError) {
        clearTransferIntent(intentScope, submittedKey);
        setPendingIntent(null);
        onPendingIntentChange(false);
        setHasUnsavedForm(true);
        await load();
      }
      setError(errorMessage(reason));
    } finally {
      setPending(false);
    }
  };

  const memberName = (memberId: string, fallback: string) =>
    household.members.find((member) => member.id === memberId)?.displayName ?? fallback;

  const recordLoanHintId = useId();
  const amountId = useId();
  const amountHintId = useId();

  // 貸付がなくても、2名以上の世帯なら「貸付を記録」から作成を始められるようにする。
  if (
    !loans.length &&
    !hasNextPage &&
    !loadError &&
    !pendingIntent &&
    !error &&
    !success &&
    household.members.length < 2
  ) {
    return null;
  }

  return (
    <section className="panel loan-panel" aria-labelledby="settlement-loan-title">
      <div className="panel-heading">
        <h2 id="settlement-loan-title" ref={repaymentFallback} tabIndex={-1}>
          貸付残高
        </h2>
        <button
          className="button button-soft"
          type="button"
          disabled={settlementPending || Boolean(recordLoanBlocked)}
          aria-describedby={recordLoanBlocked ? recordLoanHintId : undefined}
          onClick={onRecordLoan}
        >
          貸付を記録
        </button>
      </div>
      {recordLoanBlocked && (
        <small id={recordLoanHintId} className="settlement-action-hint">
          {recordLoanBlocked}
        </small>
      )}
      {error && !repaymentOpen && !pendingIntent && <InlineError message={error} />}
      {success && !repaymentOpen && <output className="settlement-confirmation">{success}</output>}
      {loadError && (
        <div className="settlement-load-error">
          <InlineError message={loadError} />
          <button className="text-button" type="button" onClick={() => void load()}>
            再試行
          </button>
        </div>
      )}
      {loading ? (
        <div className="skeleton-list">
          <i />
          <i />
        </div>
      ) : (
        loans.map((loan) => (
          <div className="loan-balance-row" key={loan.id}>
            <div>
              <b>
                {memberName(loan.borrowerMemberId, "借主")}から
                {memberName(loan.lenderMemberId, "貸主")}へ
              </b>
              <small>
                元本 {yen(loan.principalYen)} · 返済済み {yen(loan.repaidYen)}
              </small>
            </div>
            <strong>{yen(loan.balanceYen)}</strong>
            {loan.balanceYen > 0 ? (
              <button
                className="text-button"
                type="button"
                disabled={pending || Boolean(pendingIntent) || !canManageRepayments}
                onClick={(event) => {
                  repaymentTrigger.current = event.currentTarget;
                  if (selectedLoanId !== loan.id) changeLoan(loan);
                  setRepaymentOpen(true);
                }}
              >
                {selectedLoanId === loan.id && hasUnsavedForm ? "返済の入力を再開" : "返済を記録"}
              </button>
            ) : (
              <span className="settlement-state">返済済み</span>
            )}
          </div>
        ))
      )}
      {!loading && !loans.length && !loadError && (
        <p className="settlement-empty-loans">貸付はまだありません</p>
      )}
      {hasNextPage && (
        <button
          className="text-button"
          type="button"
          disabled={loadingMore}
          onClick={() => void loadMore()}
        >
          {loadingMore ? "読み込み中" : "さらに貸付を表示"}
        </button>
      )}
      {pendingIntent && (
        <button
          className="button button-soft"
          type="button"
          disabled={pending}
          onClick={(event) => {
            repaymentTrigger.current = event.currentTarget;
            setRepaymentOpen(true);
          }}
        >
          未送信の返済
        </button>
      )}
      <Dialog.Root
        open={repaymentOpen}
        disablePointerDismissal={pending}
        onOpenChange={(open) => !pending && setRepaymentOpen(open)}
      >
        <Dialog.Portal>
          <Dialog.Backdrop className="dialog-backdrop" />
          <Dialog.Popup
            className="panel dialog-popup"
            initialFocus={pendingIntent ? undefined : repaymentAmount}
            finalFocus={() =>
              repaymentTrigger.current?.isConnected && !repaymentTrigger.current.disabled
                ? repaymentTrigger.current
                : repaymentFallback.current
            }
          >
            <div className="dialog-header">
              <Dialog.Title>返済を記録</Dialog.Title>
              <Dialog.Close
                type="button"
                aria-label="閉じる"
                className="icon-button"
                disabled={pending}
              >
                <X size={18} aria-hidden="true" />
              </Dialog.Close>
            </div>
            <form className="transfer-form" aria-label="返済の記録" onSubmit={saveRepayment}>
              {error && <InlineError message={error} />}
              {success && <output className="settlement-confirmation">{success}</output>}
              <label>
                貸付
                <select
                  required
                  value={selectedLoanId}
                  disabled={pending || Boolean(pendingIntent)}
                  onChange={(event) => {
                    const loan = openLoans.find((row) => row.id === event.target.value);
                    if (loan) changeLoan(loan);
                  }}
                >
                  <option value="">貸付を選択</option>
                  {openLoans.map((loan) => (
                    <option key={loan.id} value={loan.id}>
                      {memberName(loan.borrowerMemberId, "借主")} →{" "}
                      {memberName(loan.lenderMemberId, "貸主")} {yen(loan.balanceYen)}
                    </option>
                  ))}
                </select>
              </label>
              <div className="repayment-amount-field">
                <label htmlFor={amountId}>
                  金額 <small>円</small>
                </label>
                <input
                  id={amountId}
                  ref={repaymentAmount}
                  inputMode="numeric"
                  value={amount}
                  disabled={pending || Boolean(pendingIntent)}
                  aria-invalid={amount !== "" && invalidAmount}
                  aria-describedby={selectedLoan ? amountHintId : undefined}
                  onChange={(event) => {
                    setAmount(normalizeSettlementYen(event.currentTarget.value));
                    setHasUnsavedForm(true);
                  }}
                  required
                />
                {selectedLoan && (
                  <small
                    id={amountHintId}
                    className={
                      parsedAmount > selectedLoan.balanceYen ? "payment-unbalanced" : undefined
                    }
                  >
                    {parsedAmount > selectedLoan.balanceYen
                      ? "返済額が残高を超えています"
                      : `返済可能額 ${yen(selectedLoan.balanceYen)}`}
                  </small>
                )}
              </div>
              {household.accounts.length > 0 && (
                <details
                  className="transfer-account-options"
                  open={repaymentAccountsOpen}
                  onToggle={(event) => setRepaymentAccountsOpen(event.currentTarget.open)}
                >
                  <summary>
                    口座を指定 <small>任意</small>
                  </summary>
                  <div className="transfer-form transfer-account-fields">
                    <label>
                      支払元
                      <select
                        value={paymentAccountId}
                        disabled={pending || Boolean(pendingIntent)}
                        onChange={(event) => {
                          setPaymentAccountId(event.target.value);
                          setHasUnsavedForm(true);
                        }}
                      >
                        <option value="">現金など口座外</option>
                        {household.accounts.map((account) => (
                          <option value={account.id} key={account.id}>
                            {account.name}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      入金先
                      <select
                        value={destinationAccountId}
                        disabled={pending || Boolean(pendingIntent)}
                        onChange={(event) => {
                          setDestinationAccountId(event.target.value);
                          setHasUnsavedForm(true);
                        }}
                      >
                        <option value="">口座外</option>
                        {household.accounts
                          .filter((account) => account.kind !== "CARD")
                          .map((account) => (
                            <option value={account.id} key={account.id}>
                              {account.name}
                            </option>
                          ))}
                      </select>
                    </label>
                  </div>
                </details>
              )}
              <label className="transfer-description">
                メモ <small>任意</small>
                <input
                  value={description}
                  disabled={pending || Boolean(pendingIntent)}
                  onChange={(event) => {
                    setDescription(event.target.value);
                    setHasUnsavedForm(true);
                  }}
                />
              </label>
              <button
                className="button button-primary"
                type="submit"
                disabled={
                  pending ||
                  household.members.length < 2 ||
                  (!selectedLoan && !pendingIntent) ||
                  (!pendingIntent && invalidAmount)
                }
              >
                {pending ? "記録中…" : pendingIntent ? "再試行" : "返済を記録"}
              </button>
              {!pendingIntent && (
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending}
                  onClick={() => {
                    setSelectedLoanId("");
                    setAmount("");
                    setDescription("");
                    setPaymentAccountId("");
                    setDestinationAccountId("");
                    setError("");
                    setSuccess("");
                    setHasUnsavedForm(false);
                    setRepaymentOpen(false);
                  }}
                >
                  キャンセル
                </button>
              )}
            </form>
          </Dialog.Popup>
        </Dialog.Portal>
      </Dialog.Root>
    </section>
  );
}
