import { Check, ChevronLeft, Redo2, Undo2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type SyntheticEvent } from "react";

import type { EditPurchaseItemsCommands } from "./edit-purchase-items";

import { readHouseholdPurchases } from "../../../entities/purchase";
import { type Household, type Purchase } from "../../../shared/api";
import {
  errorMessage,
  formatTokyoDateTimeLocal,
  parseTokyoDateTimeLocal,
  usePurchaseOutbox,
  type PurchaseDraft,
  formatYen,
} from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  loadPaymentAccountForMerchant,
  loadPurchaseDefaults,
  savePurchaseDefaults,
} from "../model/purchase-defaults";
import { pendingPurchaseEntryAmount } from "../model/purchase-entry-total";
import {
  emptyPurchaseItemsValue,
  restorePurchaseItemsValue,
  type PurchaseItemsValue,
} from "../model/purchase-items";
import { resolveInitialPaymentAccountId, usePurchasePayments } from "../model/purchase-payments";
import { usePurchaseDefaultHistory } from "../model/use-purchase-default-history";
import { usePurchaseDraft } from "../model/use-purchase-draft";
import { usePurchaseSubmission } from "../model/use-purchase-submission";
import { EditPurchaseDetails, EditPurchaseMerchant } from "./edit-purchase-details";
import { EditPurchasePayments } from "./edit-purchase-payments";
import { PurchaseItemsComposer } from "./purchase-items-composer";

import "./purchase-create-page.css";
import styles from "./purchase-create-page.module.css";

// 送信時に parseTokyoDateTimeLocal で解釈する値なので、初期値もAsia/Tokyoの壁時計で揃える。
const localDateTime = () => formatTokyoDateTimeLocal(new Date().toISOString());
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
  const accountIdsKey = household.accounts.map((account) => account.id).join("\u0000");
  const accountIds = useMemo(() => accountIdsKey.split("\u0000").filter(Boolean), [accountIdsKey]);
  const purchaseDefaults = useMemo(
    () => loadPurchaseDefaults(memberId, household.id, accountIds),
    [memberId, household.id, accountIds],
  );
  const purchaseDefaultHistory = usePurchaseDefaultHistory(household.id, accountIds);
  const [merchantOverride, setMerchant] = useState<string | null>(null);
  const merchant =
    merchantOverride ??
    (purchaseDefaults.merchant ||
      (purchaseDefaultHistory.loaded ? purchaseDefaultHistory.initialDefaults.merchant : ""));
  const [occurredAt, setOccurredAt] = useState(localDateTime);
  const [detailsExpanded, setDetailsExpanded] = useState(false);
  const [itemsValue, setItemsValue] = useState<PurchaseItemsValue>(emptyPurchaseItemsValue);
  const [historyAvailability, setHistoryAvailability] = useState({ undo: false, redo: false });
  const itemsCommands = useRef<EditPurchaseItemsCommands>(null);
  const composerRef = useRef<HTMLFormElement>(null);
  const [history, setHistory] = useState<Purchase[]>([]);
  const markUnsavedRef = useRef<() => void>(() => {});
  const markUnsaved = useCallback(() => markUnsavedRef.current(), []);
  const [copiedPurchase, setCopiedPurchase] = useState<Purchase | null>(null);
  const [discardOutboxKey, setDiscardOutboxKey] = useState<string | null>(null);
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!viewport) return;
    let frame = 0;
    let clearViewportHeight = viewport.height;
    const updateKeyboardInset = () => {
      window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        const composer = composerRef.current;
        const active = document.activeElement;
        if (!composer) return;
        const editing =
          active instanceof HTMLElement &&
          composer.contains(active) &&
          active.matches(
            'textarea, [contenteditable="true"], input:not([type]), input:is([type="text"], [type="search"], [type="tel"], [type="email"], [type="url"], [type="number"])',
          );
        if (!editing) clearViewportHeight = viewport.height;
        const overlap = Math.max(
          clearViewportHeight - viewport.height,
          window.innerHeight - viewport.height - viewport.offsetTop,
        );
        const keyboardOpen =
          editing &&
          window.matchMedia("(max-width: 760px)").matches &&
          Math.abs(viewport.scale - 1) < 0.01 &&
          overlap >= 80;
        composer.toggleAttribute("data-keyboard-open", keyboardOpen);
      });
    };
    updateKeyboardInset();
    viewport.addEventListener("resize", updateKeyboardInset);
    viewport.addEventListener("scroll", updateKeyboardInset);
    window.addEventListener("resize", updateKeyboardInset);
    document.addEventListener("focusin", updateKeyboardInset);
    document.addEventListener("focusout", updateKeyboardInset);
    return () => {
      window.cancelAnimationFrame(frame);
      viewport.removeEventListener("resize", updateKeyboardInset);
      viewport.removeEventListener("scroll", updateKeyboardInset);
      window.removeEventListener("resize", updateKeyboardInset);
      document.removeEventListener("focusin", updateKeyboardInset);
      document.removeEventListener("focusout", updateKeyboardInset);
    };
  }, []);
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
  const payments = usePurchasePayments(
    household,
    itemTotal,
    markUnsaved,
    purchaseDefaults.paymentAccountId,
  );
  useEffect(() => {
    if (
      !purchaseDefaultHistory.loaded ||
      purchaseDefaults.merchant ||
      merchantOverride !== null ||
      !purchaseDefaultHistory.initialDefaults.merchant
    ) {
      return;
    }
    const paymentAccountId = purchaseDefaultHistory.initialDefaults.paymentAccountId;
    if (
      paymentAccountId &&
      payments.rows.length === 1 &&
      payments.rows[0] &&
      !payments.rows[0].paymentAccountId &&
      !payments.rows[0].amountYen
    ) {
      payments.reset(paymentAccountId);
    }
  }, [
    merchantOverride,
    payments,
    purchaseDefaultHistory.initialDefaults,
    purchaseDefaultHistory.loaded,
    purchaseDefaults.merchant,
  ]);
  const updateMerchant = (value: string, useMerchantDefault = false, preserveRedo = false) => {
    if (!preserveRedo) itemsCommands.current?.invalidateRedo();
    markUnsaved();
    setMerchant(value);
    if (!useMerchantDefault || payments.rows.length !== 1) return;
    const serverPaymentAccountId = purchaseDefaultHistory.paymentAccountForMerchant(value);
    const paymentAccountId =
      serverPaymentAccountId ??
      loadPaymentAccountForMerchant(memberId, household.id, value, accountIds);
    const firstRow = payments.rows[0];
    if (
      firstRow &&
      paymentAccountId !== firstRow.paymentAccountId &&
      (serverPaymentAccountId !== undefined || paymentAccountId)
    ) {
      payments.patch(firstRow.key, { paymentAccountId });
    }
  };
  const resetPayments = payments.reset;
  const { rows: paymentRows, autoTotal: paymentAutoTotal } = payments;
  const draft = useMemo(
    () => ({
      merchant,
      occurredAt,
      paymentAllocations: paymentRows.map((payment) => ({
        paymentAccountId: payment.paymentAccountId,
        amountYen:
          paymentAutoTotal && paymentRows.length === 1 ? String(itemTotal) : payment.amountYen,
      })),
      paymentAutoTotal,
      paymentAmountManuallyEdited: payments.manualAmountEdited,
      ...itemsValue,
    }),
    [
      merchant,
      occurredAt,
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
  useEffect(() => {
    if (storageReady) onDraftChange?.(draft);
  }, [draft, onDraftChange, storageReady]);
  useEffect(() => {
    onUnsavedChanges(hasUnsavedChanges);
    return () => onUnsavedChanges(false);
  }, [hasUnsavedChanges, onUnsavedChanges]);
  useEffect(() => {
    void readHouseholdPurchases(household.id, 80)
      .then(setHistory)
      .catch(() => {});
  }, [household.id]);
  const recentPurchases = useMemo(
    () => history.filter((purchase) => purchase.status !== "DRAFT" && purchase.items.length > 0),
    [history],
  );
  const recentMerchants = useMemo(() => {
    const seen = new Set<string>();
    return purchaseDefaultHistory.recentMerchants
      .concat(recentPurchases.map((purchase) => purchase.merchant.trim()))
      .filter((name) => name && !seen.has(name) && Boolean(seen.add(name)))
      .slice(0, 5);
  }, [purchaseDefaultHistory.recentMerchants, recentPurchases]);
  const paymentAmount = payments.amount;
  const paymentDifference = payments.difference;
  const submission = usePurchaseSubmission({
    memberId,
    household,
    merchant,
    occurredAt,
    items,
    paymentRows,
    paymentAutoTotal,
    paymentAmount,
    paymentDifference,
    prepareSubmission,
    onQueued,
    idempotencyKey: sharedDraftId,
    onSaved: (clearedDraftFingerprint) => {
      const paymentAccountId = paymentRows[0]?.paymentAccountId ?? "";
      savePurchaseDefaults(memberId, household.id, {
        merchant: merchant.trim(),
        paymentAccountId,
      });
      if (sharedDraft) return;
      queued(clearedDraftFingerprint);
      setMerchant(merchant.trim());
      setOccurredAt(localDateTime());
      resetPayments(paymentAccountId);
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
  // occurredAtはAsia/Tokyoの壁時計なので、ブラウザのタイムゾーンで解釈すると表示がずれる。
  const occurredAtIso = parseTokyoDateTimeLocal(occurredAt);
  const purchaseDate = occurredAtIso ? new Date(occurredAtIso) : null;
  const dateSummary = purchaseDate
    ? purchaseDate.toLocaleString("ja-JP", {
        timeZone: "Asia/Tokyo",
        month: "numeric",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      })
    : "日時未設定";
  const handleSubmit = (event: SyntheticEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (
      pending ||
      submissionQueued ||
      !outbox.ready ||
      outbox.storageError ||
      !household.accounts.length
    )
      return;
    const submittedItems = itemsCommands.current?.prepareForSubmit();
    if (!submittedItems) return;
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
    paymentRows.some((payment) => payment.paymentAccountId || payment.amountYen.trim()),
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
    updateMerchant(purchase.merchant, false, true);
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
              disabled={sharing || !hasDraftContent}
              onClick={() => void shareDraft()}
            >
              {sharing ? "共有中" : "共有する"}
            </button>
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
          onMerchantChange={(value) => updateMerchant(value, recentMerchants.includes(value))}
        />
      </div>
      <PurchaseItemsComposer
        householdId={household.id}
        merchant={merchant}
        copiedPurchase={copiedPurchase}
        household={household}
        history={history}
        value={itemsValue}
        commandsRef={itemsCommands}
        itemTotal={itemTotal}
        itemActions={
          <>
            {historyAvailability.undo && (
              <button
                type="button"
                className="button button-soft composer-history-button"
                aria-label="元に戻す"
                title="元に戻す"
                onClick={() => {
                  const snapshot = itemsCommands.current?.undo();
                  if (snapshot && Object.hasOwn(snapshot, "merchant"))
                    setMerchant(snapshot.merchant ?? "");
                  if (snapshot && Object.hasOwn(snapshot, "copiedPurchase"))
                    setCopiedPurchase(snapshot.copiedPurchase ?? null);
                }}
              >
                <Undo2 size={16} aria-hidden />
              </button>
            )}
            {historyAvailability.redo && (
              <button
                type="button"
                className="button button-soft composer-history-button"
                aria-label="やり直す"
                title="やり直す"
                onClick={() => {
                  const snapshot = itemsCommands.current?.redo();
                  if (snapshot && Object.hasOwn(snapshot, "merchant"))
                    setMerchant(snapshot.merchant ?? "");
                  if (snapshot && Object.hasOwn(snapshot, "copiedPurchase"))
                    setCopiedPurchase(snapshot.copiedPurchase ?? null);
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
          </div>
        }
        onChange={setItemsValue}
        onDirty={markUnsaved}
        onHistoryAvailabilityChange={setHistoryAvailability}
      >
        {message && (
          <p id="purchase-submit-error" className="composer-submit-error" role="alert">
            {message}
          </p>
        )}
        {household.accounts.length > 0 && (
          <button
            type="submit"
            className="button button-primary"
            aria-describedby={message ? "purchase-submit-error" : undefined}
            disabled={pending || submissionQueued || !outbox.ready || Boolean(outbox.storageError)}
          >
            {pending
              ? "保存中…"
              : submissionQueued
                ? "送信待ち"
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
      {(outbox.storageError || draftSaveError || sharedSync?.recoveryError) && (
        <div>
          {outbox.storageError && <InlineError message={outbox.storageError} />}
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
