import { Plus } from "lucide-react";
import { useEffect, useState } from "react";

import type { Household } from "../../../shared/api";

import { useHouseholdLedger } from "../../../entities/ledger";

import "./settlement-page.css";
import { useSettlementFunding } from "../model/settlement-funding";
import { useSettlementLoanState } from "../model/settlement-loan-state";
import { useSettlementPeriod } from "../model/settlement-period";
import { useSettlementTransfer } from "../model/settlement-transfer";
import { parseSettlementYen } from "../model/settlement-view";
import { SettlementActuals } from "./settlement-actuals";
import { SettlementDeposits } from "./settlement-deposits";
import { SettlementFeedback } from "./settlement-feedback";
import { SettlementLedger } from "./settlement-ledger";
import { SettlementLoans } from "./settlement-loans";
import { SettlementPeriodPicker } from "./settlement-period-picker";
import { SettlementTransferForm } from "./settlement-transfer-form";

export function SettlementPage({
  household,
  onUnsavedChanges,
}: {
  household: Household;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const [error, setError] = useState("");
  const [success, setSuccess] = useState("");
  const [pending, setPending] = useState(false);
  const {
    entries,
    hasNextPage: ledgerHasNextPage,
    loadingMore: ledgerLoadingMore,
    moreError: ledgerMoreError,
    loadMore: loadMoreLedger,
    refresh: refreshLedger,
  } = useHouseholdLedger(household.id);
  const periodState = useSettlementPeriod(household.id, refreshLedger);
  const { load, loadError, period, setPeriod, settlement, currentSettlement } = periodState;
  const loanState = useSettlementLoanState({ setSuccess, reload: load });
  const funding = useSettlementFunding({
    household,
    period,
    settlement,
    setPending,
    setError,
    setSuccess,
    onRecorded: load,
  });
  const transfer = useSettlementTransfer({
    household,
    setPending,
    setError,
    setSuccess,
    onRecorded: async () => {
      loanState.onTransferRecorded();
      await load();
    },
  });
  useEffect(() => {
    onUnsavedChanges(
      transfer.hasUnsavedTransfer || funding.hasUnsavedFunding || loanState.hasUnsavedRepayment,
    );
    return () => onUnsavedChanges(false);
  }, [
    funding.hasUnsavedFunding,
    loanState.hasUnsavedRepayment,
    transfer.hasUnsavedTransfer,
    onUnsavedChanges,
  ]);
  const hasPendingTransfer = transfer.hasPendingTransfer || loanState.hasPendingRepayment;
  const invalidTransferAmount = parseSettlementYen(transfer.transferAmount) === null;
  return (
    <>
      <div className="page-heading">
        <h1>精算</h1>
        <SettlementPeriodPicker
          period={period}
          onChange={(nextPeriod) => {
            setPeriod(nextPeriod);
            funding.setEntryOpen(false);
            funding.patchDraft({ date: null });
          }}
        />
      </div>
      <SettlementFeedback
        error={error}
        success={success}
        loadError={loadError}
        onRetryLoad={() => void load()}
      />
      <SettlementActuals
        settlement={settlement}
        currentSettlement={currentSettlement}
        householdId={household.id}
      />
      <SettlementDeposits
        household={household}
        funding={funding}
        pending={pending}
        settlement={settlement}
      />
      <div className="settlement-panel">
        <div className="settlement-actions">
          <button
            className="button button-primary"
            type="button"
            aria-expanded={transfer.transferOpen}
            disabled={pending || loanState.hasPendingRepayment || household.members.length < 2}
            onClick={transfer.toggle}
          >
            {!transfer.transferOpen && <Plus size={16} aria-hidden="true" />}
            {transfer.transferOpen ? "入力を閉じる" : "送金を記録"}
          </button>
        </div>
        {transfer.transferOpen && (
          <SettlementTransferForm
            household={household}
            pending={pending}
            hasPendingTransfer={hasPendingTransfer}
            transferKind={transfer.transferKind}
            transferFrom={transfer.transferFrom}
            transferTo={transfer.transferTo}
            transferPaymentAccountId={transfer.transferPaymentAccountId}
            transferDestinationAccountId={transfer.transferDestinationAccountId}
            transferAmount={transfer.transferAmount}
            transferDate={transfer.transferDate}
            maxTransferDate={transfer.maxTransferDate}
            transferDescription={transfer.transferDescription}
            invalidTransferAmount={invalidTransferAmount}
            invalidTransferDate={transfer.invalidTransferDate}
            onSubmit={transfer.save}
            onKindChange={(kind) => {
              transfer.markUnsaved();
              transfer.setTransferKind(kind);
              setError("");
            }}
            onFromChange={(memberId) => {
              transfer.markUnsaved();
              transfer.setTransferFrom(memberId);
            }}
            onToChange={(memberId) => {
              transfer.markUnsaved();
              transfer.setTransferTo(memberId);
            }}
            onSwap={transfer.swapParticipants}
            onDateChange={(date) => {
              transfer.markUnsaved();
              transfer.setTransferDate(date);
            }}
            onPaymentAccountChange={(accountId) => {
              transfer.markUnsaved();
              transfer.setTransferPaymentAccountId(accountId);
            }}
            onDestinationAccountChange={(accountId) => {
              transfer.markUnsaved();
              transfer.setTransferDestinationAccountId(accountId);
            }}
            onAmountChange={(amount) => {
              transfer.markUnsaved();
              transfer.setTransferAmount(amount);
            }}
            onDescriptionChange={(description) => {
              transfer.markUnsaved();
              transfer.setTransferDescription(description);
            }}
          />
        )}
      </div>
      <SettlementLoans
        household={household}
        refreshSignal={loanState.refreshSignal}
        canRecordLoan={!hasPendingTransfer}
        canManageRepayments={!transfer.pendingTransfer}
        onRecordLoan={() => {
          transfer.prepareLoan();
        }}
        onPendingIntentChange={loanState.setHasPendingRepayment}
        onRecorded={loanState.onRepaymentRecorded}
        onUnsavedChanges={loanState.setHasUnsavedRepayment}
      />
      <SettlementLedger
        household={household}
        entries={entries}
        error={ledgerMoreError}
        hasNextPage={ledgerHasNextPage}
        loadingMore={ledgerLoadingMore}
        onLoadMore={loadMoreLedger}
      />
    </>
  );
}
