import { Dialog } from "@base-ui/react/dialog";
import { Plus, X } from "lucide-react";
import { useEffect, useId, useMemo, useRef, useState } from "react";

import type { Household } from "../../../shared/api";

import { InlineError } from "../../../shared/ui";

import "./settlement-page.css";
import {
  defaultActivitySearch,
  useSettlementActivity,
  type ActivityFilter,
} from "../model/settlement-activity";
import { settlementDepositPlan, sharedDepositDestination } from "../model/settlement-deposit-plan";
import { useSettlementFunding } from "../model/settlement-funding";
import { useSettlementLoanState } from "../model/settlement-loan-state";
import { useSettlementOverview } from "../model/settlement-overview";
import { useSettlementTransfer } from "../model/settlement-transfer";
import { parseSettlementYen } from "../model/settlement-view";
import { SettlementActuals } from "./settlement-actuals";
import { SettlementDeposits } from "./settlement-deposits";
import { SettlementFeedback } from "./settlement-feedback";
import { SettlementLedger } from "./settlement-ledger";
import { SettlementLoans } from "./settlement-loans";
import { SettlementTransferForm } from "./settlement-transfer-form";

export function SettlementPage({
  household,
  viewerId,
  onUnsavedChanges,
}: {
  household: Household;
  viewerId: string;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const intentScope = useMemo(
    () => ({ viewerId, householdId: household.id }),
    [viewerId, household.id],
  );
  const [error, setError] = useState("");
  const [success, setSuccess] = useState("");
  const [pending, setPending] = useState(false);
  const [activityFilter, setActivityFilter] = useState<ActivityFilter>("");
  const [activitySearch, setActivitySearch] = useState(defaultActivitySearch);
  const { refresh: refreshActivity, ...activity } = useSettlementActivity(
    household.id,
    activityFilter,
    activitySearch,
  );
  const { load, loadError, settlement } = useSettlementOverview(household.id, refreshActivity);
  const loanState = useSettlementLoanState({ setSuccess, reload: load });
  const funding = useSettlementFunding({
    household,
    intentScope,
    settlement,
    setPending,
    setError,
    setSuccess,
    onRecorded: load,
  });
  const transfer = useSettlementTransfer({
    household,
    intentScope,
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
  const transferHintId = useId();
  const transferTitle = useRef<HTMLHeadingElement>(null);
  const outstanding = settlement?.actuals;
  const sharedDestination = outstanding ? sharedDepositDestination(household, outstanding) : null;
  const depositPlan =
    outstanding && sharedDestination === "shared"
      ? settlementDepositPlan(
          outstanding,
          settlement?.__typename === "OpenSettlement" ? settlement.pendingPreview.differences : [],
        )
      : [];
  const availableDeposit = (memberId: string, amount: number) =>
    funding.isOpen &&
    (!funding.hasUnsavedFunding || funding.memberId === memberId) &&
    Boolean(parseSettlementYen(String(amount))) &&
    !funding.pendingFunding[memberId] &&
    household.members.some(({ id }) => id === memberId);
  const hasPrefill = depositPlan.some(({ memberId, amountYen }) =>
    availableDeposit(memberId, amountYen),
  );
  const transferBlocked =
    household.members.length < 2
      ? "送金を記録するには、設定からメンバーを招待してください。"
      : loanState.hasPendingRepayment
        ? "先に未送信の返済を再試行してください。"
        : "";
  const showTransfer =
    household.members.length >= 2 || transfer.hasPendingTransfer || transfer.hasUnsavedTransfer;
  const recordLoanBlocked =
    transferBlocked ||
    (transfer.hasPendingTransfer
      ? "先に未送信の送金を再試行してください。"
      : transfer.hasUnsavedTransfer && transfer.transferKind !== "LOAN"
        ? "入力中の送金を再開してください。"
        : "");
  return (
    <>
      <div className="page-heading settlement-page-heading">
        <h1>精算</h1>
      </div>
      <SettlementFeedback
        error={error}
        success={success}
        loadError={loadError}
        onRetryLoad={() => void load()}
      />
      <SettlementActuals
        settlement={settlement}
        loadError={loadError}
        householdId={household.id}
        sharedDestination={sharedDestination}
        depositPlan={depositPlan}
        canOpenDeposit={availableDeposit}
        pending={pending}
        onOpenDeposit={funding.openSuggestedDeposit}
      />
      <div className="settlement-entry-actions">
        <SettlementDeposits
          household={household}
          funding={funding}
          pending={pending}
          hasPrefill={hasPrefill}
        />
        {showTransfer && (
          <div className="settlement-panel">
            <Dialog.Root
              open={transfer.transferOpen}
              onOpenChange={(open) => {
                if (open !== transfer.transferOpen && !pending) transfer.toggle();
              }}
            >
              <div className="settlement-actions">
                <Dialog.Trigger
                  className="button button-soft"
                  type="button"
                  disabled={pending || Boolean(transferBlocked)}
                  aria-describedby={transferBlocked ? transferHintId : undefined}
                >
                  <Plus size={16} aria-hidden="true" />
                  {transfer.hasUnsavedTransfer ? "送金の入力を再開" : "送金を記録"}
                </Dialog.Trigger>
                {transferBlocked && (
                  <small id={transferHintId} className="settlement-action-hint">
                    {transferBlocked}
                  </small>
                )}
              </div>
              <Dialog.Portal>
                <Dialog.Backdrop className="dialog-backdrop" />
                <Dialog.Popup className="panel dialog-popup" initialFocus={transferTitle}>
                  <div className="dialog-header">
                    <Dialog.Title ref={transferTitle} tabIndex={-1}>
                      送金を記録
                    </Dialog.Title>
                    <Dialog.Close
                      className="icon-button"
                      type="button"
                      aria-label="閉じる"
                      disabled={pending}
                    >
                      <X size={18} aria-hidden="true" />
                    </Dialog.Close>
                  </div>
                  {error && <InlineError message={error} />}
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
                </Dialog.Popup>
              </Dialog.Portal>
            </Dialog.Root>
          </div>
        )}
      </div>
      <SettlementLedger
        key={household.id}
        {...activity}
        household={household}
        filter={activityFilter}
        onFilter={setActivityFilter}
        search={activitySearch}
        onSearch={setActivitySearch}
        onRevised={(action, entry) => {
          if (entry.kind === "REPAYMENT") loanState.onTransferRecorded();
          setSuccess(
            action === "cancel" ? "入出金の記録を取り消しました。" : "入出金を変更しました。",
          );
          void load();
        }}
      />
      <SettlementLoans
        household={household}
        intentScope={intentScope}
        refreshSignal={loanState.refreshSignal}
        pending={pending}
        recordLoanBlocked={recordLoanBlocked}
        canManageRepayments={!transfer.pendingTransfer}
        onRecordLoan={transfer.prepareLoan}
        onPendingIntentChange={loanState.setHasPendingRepayment}
        onRecorded={loanState.onRepaymentRecorded}
        onUnsavedChanges={loanState.setHasUnsavedRepayment}
      />
    </>
  );
}
