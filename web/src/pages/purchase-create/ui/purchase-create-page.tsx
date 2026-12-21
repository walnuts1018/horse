import { useQuery } from "@tanstack/react-query";
import { Check, ChevronLeft, Redo2, Undo2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type SyntheticEvent } from "react";

import type { EditPurchaseItemsCommands } from "./edit-purchase-items";

import { readHouseholdPurchases } from "../../../entities/purchase";
import {
  readMemberAllocationDefaults,
  type Household,
  type Purchase,
  type PurchaseRecordingInput,
} from "../../../shared/api";
import {
  errorMessage,
  formatTokyoDate,
  parseTokyoDateTimeLocal,
  usePurchaseOutbox,
  type PurchaseDraft,
  formatYen,
} from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import { pendingPurchaseEntryAmount } from "../model/purchase-entry-total";
import { invalidPurchaseItemField } from "../model/purchase-item-input";
import {
  emptyPurchaseItemsValue,
  restorePurchaseItemsValue,
  type PurchaseItemsValue,
} from "../model/purchase-items";
import { resolveInitialPaymentAccountId, usePurchasePayments } from "../model/purchase-payments";
import { latestPurchaseDefaults, restorePurchaseRecording } from "../model/purchase-recording";
import { useMobileKeyboardInset } from "../model/use-mobile-keyboard-inset";
import { usePurchaseDraft } from "../model/use-purchase-draft";
import { usePurchaseSubmission } from "../model/use-purchase-submission";
import { EditPurchaseDetails, EditPurchaseMerchant } from "./edit-purchase-details";
import { EditPurchasePayments } from "./edit-purchase-payments";
import { PurchaseDuplicateCandidatesDialog } from "./purchase-duplicate-candidates-dialog";
import { PurchaseItemsComposer } from "./purchase-items-composer";
import { PurchaseRecordingFields } from "./purchase-recording-fields";

import "./purchase-create-page.css";
import styles from "./purchase-create-page.module.css";

const localDateTime = () => formatTokyoDate(new Date().toISOString());
const sum = (numbers: number[]) => numbers.reduce((total, value) => total + value, 0);

type PurchaseCreatePageProps = {
  household: Household;
  memberId: string;
  onBack: () => void;
  onQueued: (idempotencyKey: string) => void;
  onUnsavedChanges: (unsaved: boolean) => void;
  onAccountCreated?: (householdId: string) => Promise<void>;
  sharedDraft?: PurchaseDraft;
  sharedDraftKey?: number;
  onDraftChange?: (draft: PurchaseDraft) => void;
  submissionQueued?: boolean;
  sharedDraftId?: string;
  onShareDraft?: (draft: PurchaseDraft) => Promise<void>;
  sharedSync?: {
    status: "saved" | "saving" | "conflict" | "error";
    serverDraft?: PurchaseDraft;
    error?: string;
    recoveryError?: string;
    onUseServer: () => void;
    onKeepMine: () => void;
    onRetry: () => void;
  };
};

export function PurchaseCreatePage(props: PurchaseCreatePageProps) {
  const scope = JSON.stringify([props.memberId, props.household.id]);
  return (
    <PurchaseCreatePageContent
      key={`${scope}:${props.sharedDraft ? `shared:${props.sharedDraftKey ?? 0}` : "local"}`}
      {...props}
    />
  );
}

function PurchaseCreatePageContent({
  household: householdFromServer,
  memberId,
  onBack,
  onQueued,
  onUnsavedChanges,
  onAccountCreated,
  sharedDraft,
  onDraftChange,
  submissionQueued = false,
  sharedDraftId,
  onShareDraft,
  sharedSync,
}: PurchaseCreatePageProps) {
  const [createdPayment, setCreatedPayment] = useState<{
    account: Household["accounts"][number];
    pool?: Household["pools"][number];
  } | null>(null);
  const household = useMemo(() => {
    const createdPool = createdPayment?.pool;
    const pools =
      createdPool && !householdFromServer.pools.some(({ id }) => id === createdPool.id)
        ? [...householdFromServer.pools, createdPool]
        : householdFromServer.pools;
    const configured = new Set(
      pools.filter((pool) => pool.fundingRuleVersion > 0).map(({ id }) => id),
    );
    const accounts = householdFromServer.accounts.filter(
      ({ poolId }) => poolId && configured.has(poolId),
    );
    if (createdPayment && !accounts.some(({ id }) => id === createdPayment.account.id))
      accounts.push(createdPayment.account);
    const defaultAllocation =
      createdPool && !householdFromServer.defaultAllocation.length
        ? [{ poolId: createdPool.id, poolName: createdPool.name, weight: 1 }]
        : householdFromServer.defaultAllocation;
    return { ...householdFromServer, accounts, pools, defaultAllocation };
  }, [createdPayment, householdFromServer]);
  const accountIds = household.accounts.map((account) => account.id);
  const [merchant, setMerchant] = useState("");
  const [recording, setRecording] = useState<PurchaseRecordingInput | undefined>({});
  const updateRecording = (patch: Partial<PurchaseRecordingInput>) => {
    markUnsaved();
    setRecording((current) => ({ ...current, ...patch }));
  };
  const [occurredAt, setOccurredAt] = useState(localDateTime);
  const [detailsExpanded, setDetailsExpanded] = useState(false);
  const [itemsValue, setItemsValue] = useState<PurchaseItemsValue>(emptyPurchaseItemsValue);
  const [historyAvailability, setHistoryAvailability] = useState({ undo: false, redo: false });
  const itemsCommands = useRef<EditPurchaseItemsCommands>(null);
  const undoButton = useRef<HTMLButtonElement>(null);
  const redoButton = useRef<HTMLButtonElement>(null);
  const composerRef = useRef<HTMLFormElement>(null);
  const [history, setHistory] = useState<Purchase[]>([]);
  const markUnsavedRef = useRef<() => void>(() => {});
  const markUnsaved = useCallback(() => markUnsavedRef.current(), []);
  const [copiedPurchase, setCopiedPurchase] = useState<Purchase | null>(null);
  const [discardOutboxKey, setDiscardOutboxKey] = useState<string | null>(null);
  useMobileKeyboardInset(composerRef);
  const outbox = usePurchaseOutbox(memberId, household.id);
  const householdOutbox = outbox.entries.filter(
    (entry) => entry.input.householdId === household.id,
  );
  // 送信中かどうかはリースの期限から判定するため、レンダー中ではなくタイマーで現在時刻を更新する
  const [now, setNow] = useState(() => Date.now());
  const hasLeasedEntry = householdOutbox.some((entry) => (entry.leaseUntil ?? 0) > now);
  useEffect(() => {
    if (!hasLeasedEntry) return;
    const timer = window.setInterval(() => setNow(Date.now()), 5000);
    return () => window.clearInterval(timer);
  }, [hasLeasedEntry]);
  const enabledCategories = household.categories.filter((category) => !category.archived);
  const isEnabledCategory = (id: string | null | undefined): id is string =>
    Boolean(id && enabledCategories.some((category) => category.id === id));
  const { itemName, itemAmount, items } = itemsValue;
  const itemTotal =
    sum(items.map((item) => Number(item.amount) || 0)) +
    pendingPurchaseEntryAmount(itemName, itemAmount);
  const payments = usePurchasePayments(household, itemTotal, markUnsaved);
  const updateMerchant = (value: string, preserveRedo = false) => {
    if (!preserveRedo) itemsCommands.current?.invalidateRedo();
    markUnsaved();
    setMerchant(value);
  };
  const resetPayments = payments.reset;
  const { rows: paymentRows, autoTotal: paymentAutoTotal } = payments;
  const occurredAtIso = parseTokyoDateTimeLocal(
    occurredAt.includes("T") ? occurredAt : `${occurredAt}T00:00`,
  );
  const allocationDate = occurredAtIso ? formatTokyoDate(occurredAtIso) : "";
  const draft = useMemo(
    () => ({
      merchant,
      occurredAt,
      ...(recording
        ? { recording }
        : {
            paymentAllocations: paymentRows.map((payment) => ({
              paymentAccountId: payment.paymentAccountId,
              amountYen:
                paymentAutoTotal && paymentRows.length === 1
                  ? String(itemTotal)
                  : payment.amountYen,
            })),
            paymentAutoTotal,
            paymentAmountManuallyEdited: payments.manualAmountEdited,
          }),
      ...itemsValue,
    }),
    [
      merchant,
      occurredAt,
      recording,
      paymentRows,
      paymentAutoTotal,
      payments.manualAmountEdited,
      itemTotal,
      itemsValue,
    ],
  );
  const draftPersistence = usePurchaseDraft({
    memberId,
    householdId: household.id,
    draft,
    restore: (loaded) => {
      setMerchant(loaded.merchant);
      setOccurredAt(loaded.occurredAt || localDateTime());
      setRecording(restorePurchaseRecording(loaded));
      if (loaded.paymentAllocations?.length) {
        payments.setRows(
          loaded.paymentAllocations.map((payment) => ({
            key: crypto.randomUUID(),
            paymentAccountId:
              (loaded.paymentAllocations?.length === 1
                ? resolveInitialPaymentAccountId(accountIds, payment.paymentAccountId)
                : payment.paymentAccountId) ?? "",
            amountYen: payment.amountYen,
          })),
        );
        payments.setAutoTotal(loaded.paymentAutoTotal ?? false);
        payments.setManualAmountEdited(
          loaded.paymentAmountManuallyEdited ??
            (loaded.paymentAllocations.length === 1 && loaded.paymentAutoTotal === false),
        );
      } else {
        payments.setRows([
          {
            key: crypto.randomUUID(),
            paymentAccountId:
              resolveInitialPaymentAccountId(accountIds, loaded.paymentAccountId || undefined) ??
              "",
            amountYen: "",
          },
        ]);
        payments.setAutoTotal(true);
        payments.setManualAmountEdited(false);
      }
      setItemsValue(restorePurchaseItemsValue(loaded, isEnabledCategory));
    },
    onLoadError: (error) => setMessage(error.message),
    onUnsavedChanges,
    mode: sharedDraft ? "shared" : "local",
    initialDraft: sharedDraft,
  });
  // refはレンダー中に書き換えると再レンダーで巻き戻るため、コミット後に最新値を反映する
  useEffect(() => {
    markUnsavedRef.current = draftPersistence.markUnsaved;
  }, [draftPersistence.markUnsaved]);
  const {
    storageReady,
    hasUnsavedChanges,
    saveError: draftSaveError,
    persistDraft,
    queued,
    prepareSubmission,
    recoveries,
    activeRecoveryId,
    restoreRecovery,
  } = draftPersistence;
  const memberDefaults = useQuery({
    queryKey: ["member-allocation-defaults", memberId, household.id, allocationDate],
    queryFn: () => readMemberAllocationDefaults(household.id, allocationDate),
    enabled: Boolean(storageReady && recording && allocationDate),
    retry: false,
  }).data;
  useEffect(() => {
    if (storageReady) onDraftChange?.(draft);
  }, [draft, onDraftChange, storageReady]);
  useEffect(() => {
    onUnsavedChanges(hasUnsavedChanges);
    return () => onUnsavedChanges(false);
  }, [hasUnsavedChanges, onUnsavedChanges]);
  useEffect(() => {
    let active = true;
    void readHouseholdPurchases(household.id, 80, true)
      .then((purchases) => {
        if (active) setHistory(purchases);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [household.id]);
  const recentPurchases = useMemo(
    () =>
      history.filter(
        (purchase) =>
          purchase.status !== "DRAFT" &&
          purchase.reviewStatus !== "REJECTED" &&
          purchase.items.length > 0,
      ),
    [history],
  );
  const storeDefaults = latestPurchaseDefaults(recentPurchases, merchant, household.members);
  const storeHistory = storeDefaults ? [storeDefaults.purchase] : [];
  const recentMerchants = useMemo(() => {
    const seen = new Set<string>();
    return recentPurchases
      .map((purchase) => purchase.merchant.trim())
      .filter((name) => name && !seen.has(name) && Boolean(seen.add(name)))
      .slice(0, 5);
  }, [recentPurchases]);
  const paymentAmount = payments.amount;
  const paymentDifference = payments.difference;
  const submission = usePurchaseSubmission({
    memberId,
    household,
    merchant,
    occurredAt,
    items,
    recording,
    paymentRows,
    paymentAutoTotal,
    paymentAmount,
    paymentDifference,
    prepareSubmission,
    onQueued,
    idempotencyKey: sharedDraftId,
    onSaved: (clearedDraftFingerprint) => {
      if (sharedDraft) return;
      queued(clearedDraftFingerprint);
      setMerchant("");
      setOccurredAt(localDateTime());
      resetPayments();
      setRecording({});
      setItemsValue(emptyPurchaseItemsValue());
      itemsCommands.current?.reset();
    },
  });
  const { pending, message, setMessage, fieldError, clearFieldError, submit } = submission;
  const [dismissedFieldError, setDismissedFieldError] = useState<typeof fieldError>(null);
  const showDetails =
    detailsExpanded || (fieldError?.field === "occurredAt" && fieldError !== dismissedFieldError);
  useEffect(() => {
    if (!fieldError) return;
    const input = composerRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    input?.focus({ preventScroll: true });
    input?.scrollIntoView({ block: "center" });
  }, [fieldError]);
  const [sharing, setSharing] = useState(false);
  const shareDraft = async () => {
    if (!onShareDraft || sharing) return;
    setSharing(true);
    try {
      await persistDraft();
      await onShareDraft(draft);
    } catch (reason) {
      setMessage(errorMessage(reason));
    } finally {
      setSharing(false);
    }
  };
  const purchaseDate = occurredAtIso ? new Date(occurredAtIso) : null;
  const dateSummary = purchaseDate
    ? purchaseDate.toLocaleString("ja-JP", {
        timeZone: "Asia/Tokyo",
        month: "numeric",
        day: "numeric",
        ...(occurredAt.includes("T") ? { hour: "2-digit", minute: "2-digit" } : {}),
      })
    : "日時未設定";
  const handleSubmit = (event: SyntheticEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (
      pending ||
      submissionQueued ||
      !outbox.ready ||
      outbox.storageError ||
      (!recording && !household.accounts.length)
    )
      return;
    const submittedItems = itemsCommands.current?.prepareForSubmit();
    if (!submittedItems) return;
    if (recording) {
      void submit(event, { items: submittedItems });
      return;
    }
    const submittedItemTotal = sum(submittedItems.map((item) => Number(item.amount) || 0));
    const submittedPaymentAmount = (payment: (typeof paymentRows)[number]) =>
      paymentAutoTotal && paymentRows.at(-1)?.key === payment.key
        ? submittedItemTotal -
          paymentRows.slice(0, -1).reduce((total, row) => total + (Number(row.amountYen) || 0), 0)
        : payments.amount(payment);
    const lastSubmittedPayment = paymentRows[paymentRows.length - 1];
    const submittedAutoRemainder =
      paymentAutoTotal && paymentRows.length > 1 && lastSubmittedPayment
        ? submittedPaymentAmount(lastSubmittedPayment)
        : undefined;
    const submittedPaymentDifference =
      submittedAutoRemainder !== undefined && submittedAutoRemainder < 0
        ? submittedAutoRemainder
        : submittedItemTotal -
          paymentRows.reduce((total, payment) => total + submittedPaymentAmount(payment), 0);
    void submit(event, {
      items: submittedItems,
      paymentAmount: submittedPaymentAmount,
      paymentDifference: submittedPaymentDifference,
    });
  };
  const hasDraftContent = Boolean(
    merchant.trim() ||
    itemName.trim() ||
    itemAmount ||
    items.length ||
    (recording
      ? recording.payer ||
        recording.paymentIdentifier?.trim() ||
        recording.memberAllocations?.length
      : paymentRows.some((payment) => payment.paymentAccountId || payment.amountYen.trim())),
  );
  const copyPurchaseItems = (purchase: Purchase, mode: "replace" | "append") => {
    itemsCommands.current?.copy(purchase, mode);
    const firstCopiedRow = mode === "append" ? items.length : 0;
    requestAnimationFrame(() => {
      const input = composerRef.current?.querySelector<HTMLInputElement>(
        `[data-grid-row="${firstCopiedRow}"][data-grid-column="name"]`,
      );
      if (!input) return;
      input.focus({ preventScroll: true });
      input.scrollIntoView({ block: "nearest", inline: "nearest" });
    });
    updateMerchant(purchase.merchant, true);
    setCopiedPurchase({ ...purchase });
    setMessage("");
  };
  if (!storageReady)
    return (
      <output className="loading-screen">
        <span>{message || "下書きを読み込んでいます"}</span>
      </output>
    );
  return (
    <form ref={composerRef} className={`composer ${styles.composer}`} onSubmit={handleSubmit}>
      <div className={`composer-heading ${styles.heading}`}>
        <div>
          <button type="button" className="back-link" aria-label="戻る" onClick={onBack}>
            <ChevronLeft size={20} aria-hidden />
          </button>
          <h1>{sharedDraft ? "共有下書き" : "買い物を追加"}</h1>
        </div>
        <div className={styles.headingActions}>
          {!sharedDraft && onShareDraft && (
            <button
              type="button"
              className="button button-soft"
              aria-describedby={hasDraftContent ? undefined : "purchase-share-reason"}
              disabled={sharing || !hasDraftContent}
              onClick={() => void shareDraft()}
            >
              {sharing ? "共有中" : "共有する"}
            </button>
          )}
          {!sharedDraft && onShareDraft && !hasDraftContent && (
            <small id="purchase-share-reason">内容を入力すると共有できます。</small>
          )}
          {sharedSync?.status === "saving" && <output>同期中</output>}
        </div>
      </div>
      {sharedSync?.status === "conflict" && sharedSync.serverDraft && (
        <section className={`panel ${styles.sharedConflict}`} aria-live="polite">
          <h2>別の編集があります</h2>
          <p>
            {sharedSync.serverDraft.merchant || "店名未入力"} ·{" "}
            {sharedSync.serverDraft.items.length}件 ·{" "}
            {formatYen(
              sharedSync.serverDraft.items.reduce(
                (total, item) => total + (Number(item.amount) || 0),
                0,
              ),
            )}
          </p>
          <div>
            <button type="button" className="button button-soft" onClick={sharedSync.onUseServer}>
              サーバー版を使う
            </button>
            <button type="button" className="button button-primary" onClick={sharedSync.onKeepMine}>
              手元の内容を保存
            </button>
          </div>
        </section>
      )}
      {sharedSync?.status === "error" && sharedSync.error && (
        <section className={styles.sharedConflict} role="alert">
          <InlineError message={sharedSync.error} />
          <button type="button" className="text-button" onClick={sharedSync.onRetry}>
            再試行
          </button>
        </section>
      )}
      <div className={`panel purchase-meta-form ${styles.merchant}`}>
        <EditPurchaseMerchant
          merchant={merchant}
          recentMerchants={recentMerchants}
          onMerchantChange={updateMerchant}
        />
      </div>
      <PurchaseItemsComposer
        householdId={household.id}
        merchant={merchant}
        copiedPurchase={copiedPurchase}
        household={household}
        history={storeHistory}
        value={itemsValue}
        commandsRef={itemsCommands}
        itemTotal={itemTotal}
        memberAllocation={
          recording
            ? {
                defaults: recording.memberAllocations?.length
                  ? recording.memberAllocations
                  : memberDefaults,
                defaultLabel: recording.memberAllocations?.length ? "会計の比率" : "既定",
              }
            : undefined
        }
        itemActions={
          <>
            {historyAvailability.undo && (
              <button
                type="button"
                className="button button-soft composer-history-button"
                ref={undoButton}
                aria-label="元に戻す"
                title="元に戻す"
                onClick={() => {
                  const snapshot = itemsCommands.current?.undo();
                  if (snapshot && Object.hasOwn(snapshot, "merchant"))
                    setMerchant(snapshot.merchant ?? "");
                  if (snapshot && Object.hasOwn(snapshot, "copiedPurchase"))
                    setCopiedPurchase(snapshot.copiedPurchase ?? null);
                  requestAnimationFrame(() => {
                    if (document.activeElement === document.body) redoButton.current?.focus();
                  });
                }}
              >
                <Undo2 size={16} aria-hidden />
              </button>
            )}
            {historyAvailability.redo && (
              <button
                type="button"
                className="button button-soft composer-history-button"
                ref={redoButton}
                aria-label="やり直す"
                title="やり直す"
                onClick={() => {
                  const snapshot = itemsCommands.current?.redo();
                  if (snapshot && Object.hasOwn(snapshot, "merchant"))
                    setMerchant(snapshot.merchant ?? "");
                  if (snapshot && Object.hasOwn(snapshot, "copiedPurchase"))
                    setCopiedPurchase(snapshot.copiedPurchase ?? null);
                  requestAnimationFrame(() => {
                    if (document.activeElement === document.body) undoButton.current?.focus();
                  });
                }}
              >
                <Redo2 size={16} aria-hidden />
              </button>
            )}
          </>
        }
        classNames={{
          items: styles.items,
          itemHeading: styles.itemHeading,
          itemTable: styles.itemTable,
          itemList: styles.itemList,
          entryForm: styles.entryForm,
          entryHint: styles.entryHint,
          entryInputTarget: styles.entryInputTarget,
          bottom: styles.bottom,
        }}
        details={
          <div className={styles.paymentAndDetails}>
            {recording ? (
              <PurchaseRecordingFields
                members={household.members}
                recording={recording}
                suggestedPayer={storeDefaults?.payer}
                suggestedWeights={storeDefaults?.weights}
                items={items}
                pendingAmount={pendingPurchaseEntryAmount(itemName, itemAmount)}
                defaults={memberDefaults}
                onChange={updateRecording}
              />
            ) : (
              <EditPurchasePayments
                household={household}
                memberId={memberId}
                history={recentPurchases}
                rows={paymentRows}
                fieldError={fieldError?.field === "occurredAt" ? null : fieldError}
                autoTotal={paymentAutoTotal}
                itemTotal={itemTotal}
                difference={paymentDifference}
                onSetAutoTotal={(enabled, amount) => {
                  markUnsaved();
                  const lastPaymentKey = paymentRows.at(-1)?.key;
                  if (lastPaymentKey) clearFieldError("paymentAmount", lastPaymentKey);
                  payments.setAutoTotal(enabled, amount);
                }}
                onAdd={payments.add}
                onPatch={(key, patch) => {
                  if (patch.paymentAccountId !== undefined) clearFieldError("paymentAccount", key);
                  if (patch.amountYen !== undefined) clearFieldError("paymentAmount", key);
                  payments.patch(key, patch);
                }}
                onRemove={(key) => {
                  clearFieldError("paymentAccount", key);
                  clearFieldError("paymentAmount", key);
                  payments.remove(key);
                }}
                onAccountCreated={(account, pool) => {
                  setCreatedPayment({ account, pool });
                  setMessage("");
                  markUnsaved();
                  payments.setRows([
                    { key: crypto.randomUUID(), paymentAccountId: account.id, amountYen: "" },
                  ]);
                  payments.setAutoTotal(true);
                  payments.setManualAmountEdited(false);
                  void onAccountCreated?.(household.id).catch(() => {});
                  requestAnimationFrame(() => {
                    composerRef.current
                      ?.querySelector<HTMLElement>('button[type="submit"]:not(:disabled)')
                      ?.focus({ preventScroll: true });
                  });
                }}
              />
            )}
            <EditPurchaseDetails
              occurredAt={occurredAt}
              recentPurchases={recentPurchases}
              currentItemCount={items.length}
              occurredAtError={fieldError?.field === "occurredAt"}
              summary={<span className={styles.summarySecondary}>{dateSummary}</span>}
              detailsExpanded={showDetails}
              onToggleDetails={() => {
                setDetailsExpanded(!showDetails);
                setDismissedFieldError(fieldError);
              }}
              classNames={{
                details: styles.details,
                summary: styles.detailsSummary,
                summaryToggle: styles.detailsSummaryToggle,
                detailsFields: styles.detailsFields,
              }}
              onOccurredAtChange={(value) => {
                markUnsaved();
                clearFieldError("occurredAt");
                setOccurredAt(value);
              }}
              onCopyPurchase={copyPurchaseItems}
            />
            <div>
              <PurchaseDuplicateCandidatesDialog
                householdId={household.id}
                date={allocationDate}
                merchant={merchant}
                amount={
                  itemTotal >= 0 &&
                  (items.length > 0 ||
                    invalidPurchaseItemField({ name: itemName, amount: itemAmount }) === null)
                    ? itemTotal
                    : undefined
                }
              />
            </div>
          </div>
        }
        onChange={setItemsValue}
        onDirty={markUnsaved}
        onHistoryAvailabilityChange={setHistoryAvailability}
      >
        {(message || outbox.storageError) && (
          <p id="purchase-submit-error" className="composer-submit-error" role="alert">
            {message || outbox.storageError}
          </p>
        )}
        {(recording || household.accounts.length > 0) && (
          <button
            type="submit"
            className="button button-primary"
            aria-describedby={message || outbox.storageError ? "purchase-submit-error" : undefined}
            disabled={pending || submissionQueued || !outbox.ready || Boolean(outbox.storageError)}
          >
            {pending
              ? "保存中…"
              : submissionQueued
                ? "送信待ち"
                : outbox.storageError
                  ? "保存できません"
                  : !outbox.ready
                    ? "保存の準備中…"
                    : outbox.online
                      ? "記録する"
                      : "送信待ちにする"}
            <Check size={16} aria-hidden="true" />
          </button>
        )}
      </PurchaseItemsComposer>
      {householdOutbox.length > 0 && (
        <section className={`panel purchase-outbox ${styles.outbox}`}>
          <div className={`panel-heading ${styles.outboxHeading}`}>
            <div>
              <h2 className={styles.outboxCount}>送信待ち {householdOutbox.length}件</h2>
            </div>
          </div>
          {householdOutbox.map((entry) => {
            const failed = entry.status === "FAILED";
            const sending = (entry.leaseUntil ?? 0) > now;
            const status = failed
              ? "送信失敗"
              : sending
                ? "送信中"
                : !outbox.online
                  ? "オフライン保存済み"
                  : "送信待ち";
            return (
              <div className={styles.outboxRow} key={entry.input.idempotencyKey}>
                <div>
                  <b>{entry.input.merchant || "店名未入力"}</b>
                  <small>
                    {status} ·{" "}
                    {formatYen(
                      entry.input.items.reduce((total, item) => total + item.amountYen, 0),
                    )}
                  </small>
                  {entry.lastError && (
                    <small className={styles.outboxError}>{entry.lastError}</small>
                  )}
                </div>
                <div className={styles.outboxActions}>
                  {failed && (
                    <button
                      type="button"
                      className="text-button"
                      onClick={() =>
                        void outbox
                          .retry(entry.input.idempotencyKey)
                          .catch((reason) => setMessage(errorMessage(reason)))
                      }
                    >
                      再送
                    </button>
                  )}
                  <button
                    type="button"
                    className="text-button"
                    disabled={sending}
                    onClick={() => setDiscardOutboxKey(entry.input.idempotencyKey)}
                  >
                    破棄
                  </button>
                </div>
              </div>
            );
          })}
        </section>
      )}
      {activeRecoveryId && <output>復元用の下書き</output>}
      {recoveries
        .filter(({ id }) => id !== activeRecoveryId)
        .map((recovery) => (
          <button
            key={recovery.id}
            type="button"
            className="text-button"
            disabled={hasUnsavedChanges || pending}
            onClick={() => restoreRecovery(recovery)}
          >
            下書きを復元 ({new Date(recovery.savedAt).toLocaleString("ja-JP")})
          </button>
        ))}
      {(draftSaveError || sharedSync?.recoveryError) && (
        <div>
          {sharedSync?.recoveryError && <InlineError message={sharedSync.recoveryError} />}
          {draftSaveError && (
            <div className={styles.draftSaveFailure} role="alert">
              <InlineError message={draftSaveError} />
              <button type="button" className="text-button" onClick={() => void persistDraft()}>
                保存を再試行
              </button>
            </div>
          )}
        </div>
      )}
      <ConfirmDialog
        open={discardOutboxKey !== null}
        onOpenChange={(open) => {
          if (!open) setDiscardOutboxKey(null);
        }}
        title="送信待ちの買い物を破棄しますか？"
        description="オフライン保存されているこの買い物の下書きを削除します。この操作は取り消せません。"
        confirmLabel="破棄する"
        tone="danger"
        onConfirm={() => {
          const target = discardOutboxKey;
          setDiscardOutboxKey(null);
          if (!target) return;
          void outbox.discard(target).catch((reason) => setMessage(errorMessage(reason)));
        }}
      />
    </form>
  );
}
