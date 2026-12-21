import { useQuery } from "@tanstack/react-query";
import { Pencil, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import {
  applyCorrectionProposals,
  PurchaseTimeInput,
  previewCorrectionProposals,
  previewItemMetadataChanges,
  type CorrectionPreview,
} from "../../../entities/purchase";
import { makeIdempotencyKey, type Household, type Purchase } from "../../../shared/api";
import { errorMessage, formatYen, MAX_YEN } from "../../../shared/lib";
import { EditSurface as Dialog, InlineError } from "../../../shared/ui";
import {
  correctRecordedPurchase,
  createCorrectionDraft,
  readRecordedPurchaseBaseline,
  type CorrectRecordedPurchaseInput,
  type CorrectionDetailPatch,
} from "../api/correct-recorded-purchase";
import {
  correctionDetailChanges,
  correctionItemMetadataChanges,
  type DetailDraft,
  recordedDateFields,
} from "../model/detail-correction";
import {
  correctionChanges,
  correctionWeightMax,
  initialCorrectionBaseline,
  payerValue,
  type CorrectionBaseline,
} from "../model/recorded-purchase-correction";
import { RecordedCorrectionFields } from "./recorded-correction-fields";
import { RecordedCorrectionSummary, type PreparedDetails } from "./recorded-correction-summary";

import styles from "./correct-recorded-purchase-form.module.css";

type Draft = {
  amount?: string;
  payer?: string;
  weights?: Record<string, string>;
  reason: string;
};

const closedItemCancellation = "締め済みの期間のため、品目は取り消せません。";

type Request = Omit<CorrectRecordedPurchaseInput, "idempotencyKey">;
type DetailConfirmation = {
  details: PreparedDetails;
  reason: string;
  proposalId: string;
  preview: CorrectionPreview;
};

export function CorrectRecordedPurchaseForm({
  household,
  purchase,
  open,
  disabled,
  onOpen,
  onDirty,
  onCancel,
  onSaved,
}: {
  household: Household;
  purchase: Purchase;
  open: boolean;
  disabled: boolean;
  onOpen: () => void;
  onDirty: () => void;
  onCancel: () => void;
  onSaved: () => Promise<void> | void;
}) {
  const [initialPurchase, setInitialPurchase] = useState(purchase);
  const [draft, setDraft] = useState<Draft>({ reason: "" });
  const [confirmation, setConfirmation] = useState<Request | null>(null);
  const [detail, setDetail] = useState<DetailDraft>({});
  const [metadata, setMetadata] = useState<DetailDraft>({});
  const [itemToCancel, setItemToCancel] = useState("");
  const [detailConfirmation, setDetailConfirmation] = useState<DetailConfirmation | null>(null);
  const [discard, setDiscard] = useState(false);
  const [showWeights, setShowWeights] = useState(false);
  const [editMode, setEditMode] = useState<"effective" | "time" | "metadata">("effective");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const attempt = useRef<{ payload: string; key: string }>(null);
  const detailAttempt = useRef<{ payload: string; key: string; proposalId?: string }>(null);
  const busy = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const hintId = useId();
  const amountId = useId();
  const hasHistory = (initialPurchase.recordedAdjustments?.length ?? 0) > 0;
  const currentCorrection = useQuery({
    queryKey: ["recorded-purchase-baseline", initialPurchase.id, initialPurchase.revision],
    queryFn: ({ signal }) => readRecordedPurchaseBaseline(initialPurchase.id, signal),
    enabled: open,
    gcTime: 0,
    retry: false,
  });
  const editable = currentCorrection.data?.editable;
  const timeOnly = editable?.timeOnly === true;
  const metadataMode = timeOnly && editMode === "metadata";
  const detailBaseline = timeOnly && editMode === "effective" ? null : (editable ?? null);
  const cancellationClosed = purchase.status === "CLOSED";
  const cancellableItems =
    !cancellationClosed && editable?.canCancelItems
      ? editable.items.filter((item) => !item.cancelled)
      : [];
  const cancellationItem = cancellableItems.find((item) => item.id === itemToCancel);
  const cancellationApprovalClosed =
    cancellationClosed &&
    detailConfirmation?.details.kind === "patch" &&
    Boolean(detailConfirmation.details.patch.cancelItemId);
  const initialBaseline = initialCorrectionBaseline(initialPurchase, household.members);
  const baseline: CorrectionBaseline | undefined = currentCorrection.data
    ? {
        ...currentCorrection.data,
        ...(hasHistory ? {} : { weights: initialBaseline.weights }),
      }
    : undefined;
  const stale =
    purchase.revision !== initialPurchase.revision ||
    (currentCorrection.data !== undefined &&
      currentCorrection.data.revision !== initialPurchase.revision);
  const amount = draft.amount ?? (baseline ? String(baseline.totalYen) : "");
  const originalPayer = baseline ? payerValue(baseline.payer) : "unknown";
  const payer = draft.payer ?? originalPayer;
  const { changes, issue } = baseline
    ? correctionChanges(baseline, { amount, payer, weights: draft.weights })
    : { changes: null, issue: undefined };
  const hint = stale
    ? "会計が更新されました。閉じて最新の内容を開き直してください。"
    : issue
      ? issue
      : changes
        ? !draft.reason.trim()
          ? "訂正理由を入力してください。"
          : ""
        : "合計・支払元・負担割合のいずれかを変更してください。";
  const reason = draft.reason.trim();
  const canSubmit = !pending && !stale && Boolean(changes) && Boolean(reason);
  const changedDetails =
    editable && baseline
      ? correctionDetailChanges(editable, baseline.payer, detail)
      : { patch: null };
  const changedMetadata = editable
    ? correctionItemMetadataChanges(editable, metadata)
    : { patch: null };
  const detailChanges = metadataMode ? changedMetadata : changedDetails;
  const editedEffective =
    (draft.amount !== undefined || draft.payer !== undefined || draft.weights !== undefined) &&
    Boolean(changes || issue);
  const clean =
    !editedEffective &&
    reason === "" &&
    !itemToCancel &&
    ![changedDetails, changedMetadata].some(({ patch, issue: validation }) => patch || validation);
  const detailHint = stale
    ? "会計が更新されました。閉じて最新の内容を開き直してください。"
    : (detailChanges.issue ??
      (!detailChanges.patch
        ? "訂正する項目を選んでください。"
        : !reason
          ? "訂正理由を入力してください。"
          : ""));
  const canPreviewDetails = !pending && !stale && Boolean(detailChanges.patch) && Boolean(reason);

  const memberName = (id: string) =>
    household.members.find((member) => member.id === id)?.displayName ??
    "現在は参加していないメンバー";
  const payerLabel = (value: string) =>
    value === "shared"
      ? "共用"
      : value.startsWith("member:")
        ? memberName(value.slice(7))
        : "未確認";

  const heading = discard
    ? "訂正内容を破棄しますか？"
    : confirmation || detailConfirmation
      ? "訂正内容の確認"
      : "会計の訂正";

  useEffect(() => {
    const element = title.current;
    if (open && element?.textContent === heading) element.focus({ preventScroll: true });
  }, [heading, open]);

  const change = (update: Partial<Draft>) => {
    onDirty();
    setError("");
    setDraft((current) => ({ ...current, ...update }));
  };
  const requestClose = () => {
    if (busy.current) return;
    if (discard) setDiscard(false);
    else if (detailConfirmation) setDetailConfirmation(null);
    else if (confirmation) setConfirmation(null);
    else if (!clean) setDiscard(true);
    else onCancel();
  };
  const save = async () => {
    if (!confirmation || busy.current || stale) return;
    const input = confirmation;
    const payload = JSON.stringify(input);
    if (attempt.current?.payload !== payload)
      attempt.current = { payload, key: makeIdempotencyKey() };
    busy.current = true;
    setPending(true);
    setError("");
    try {
      await correctRecordedPurchase({ ...input, idempotencyKey: attempt.current.key });
      await onSaved();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  const prepareDetails = async (patch: CorrectionDetailPatch) => {
    if (!reason || pending || stale || busy.current) return;
    const input = {
      expectedRevision: initialPurchase.revision,
      reason,
      patch,
    };
    const payload = JSON.stringify(input);
    if (detailAttempt.current?.payload !== payload)
      detailAttempt.current = { payload, key: makeIdempotencyKey() };
    const request = detailAttempt.current;
    busy.current = true;
    setPending(true);
    setError("");
    try {
      const proposalId =
        request.proposalId ??
        (await createCorrectionDraft(initialPurchase.id, { ...input, idempotencyKey: request.key }))
          .proposalId;
      request.proposalId = proposalId;
      const preview = await previewCorrectionProposals(household.id, [proposalId]);
      const [preparedChange] = preview.changes;
      if (
        !preview.preview_id ||
        preview.conflicts.length ||
        preview.changes.length !== 1 ||
        preparedChange?.purchase_id !== initialPurchase.id ||
        preparedChange.proposal_ids.length !== 1 ||
        preparedChange.proposal_ids[0] !== proposalId
      ) {
        throw new Error("訂正内容を確認できませんでした。会計を開き直してください。");
      }
      let details: PreparedDetails;
      if (input.patch.itemMetadata) {
        const metadataChanges = previewItemMetadataChanges(
          preparedChange,
          input.patch.itemMetadata,
        );
        if (!metadataChanges) {
          throw new Error("品目の変更内容を取得できませんでした。確認をやり直してください。");
        }
        details = {
          kind: "metadata",
          changes: metadataChanges,
          beforeYen: preparedChange.before_yen,
          afterYen: preparedChange.after_yen,
        };
      } else {
        details = { kind: "patch", patch: input.patch };
      }
      setDetailConfirmation({ details, reason, proposalId, preview });
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  const applyDetails = async () => {
    if (
      !detailConfirmation?.preview.preview_id ||
      busy.current ||
      stale ||
      cancellationApprovalClosed
    )
      return;
    busy.current = true;
    setPending(true);
    setError("");
    try {
      await applyCorrectionProposals(
        household.id,
        [detailConfirmation.proposalId],
        detailConfirmation.preview.preview_id,
      );
      await onSaved();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  const editableWeights = baseline?.weights ?? [];
  const extraPayer =
    originalPayer.startsWith("member:") &&
    !household.members.some(
      ({ id }) => payerValue({ kind: "MEMBER", memberId: id }) === originalPayer,
    );

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending || !clean}
      onOpenChange={(next, event) => {
        if (!next) {
          if (pending || !clean || discard || confirmation || detailConfirmation) event.cancel();
          requestClose();
          return;
        }
        setInitialPurchase(purchase);
        setDraft({ reason: "" });
        setDetail({});
        setMetadata({});
        setItemToCancel("");
        setDetailConfirmation(null);
        detailAttempt.current = null;
        setShowWeights(false);
        setEditMode("effective");
        setConfirmation(null);
        setDiscard(false);
        setError("");
        onOpen();
      }}
    >
      <Dialog.Trigger
        ref={trigger}
        className={`icon-button ${styles.trigger}`}
        type="button"
        aria-label="会計を訂正"
        title={disabled ? "メモの編集を終えてから会計を訂正" : "会計を訂正"}
        disabled={disabled}
      >
        <Pencil aria-hidden="true" size={18} />
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className={`dialog-popup ${styles.popup}`}
          initialFocus={title}
          finalFocus={trigger}
        >
          <header className={styles.header}>
            <Dialog.Title ref={title} tabIndex={-1}>
              {heading}
            </Dialog.Title>
            {!discard && !confirmation && !detailConfirmation && (
              <Dialog.Close className="icon-button" aria-label="閉じる" disabled={pending}>
                <X size={18} aria-hidden="true" />
              </Dialog.Close>
            )}
          </header>
          {editable && timeOnly && !discard && !confirmation && !detailConfirmation && (
            <fieldset className={styles.allocations} disabled={pending || stale}>
              <legend>訂正する内容</legend>
              <label>
                <input
                  type="radio"
                  name={hintId}
                  checked={editMode === "effective"}
                  onChange={() => {
                    setError("");
                    setEditMode("effective");
                  }}
                />
                合計・支払元・負担割合
              </label>
              <label>
                <input
                  type="radio"
                  name={hintId}
                  checked={editMode === "time"}
                  onChange={() => {
                    setError("");
                    setEditMode("time");
                  }}
                />
                時刻だけ
              </label>
              {editable.items.some(({ cancelled }) => !cancelled) && (
                <label>
                  <input
                    type="radio"
                    name={hintId}
                    checked={editMode === "metadata"}
                    onChange={() => {
                      setEditMode("metadata");
                      setError("");
                    }}
                  />
                  {editable.canCancelItems ? "品目名・カテゴリ" : "品目名"}
                </label>
              )}
            </fieldset>
          )}
          {discard ? (
            <div className={styles.actions}>
              <button
                className="button button-soft"
                type="button"
                onClick={() => setDiscard(false)}
              >
                編集を続ける
              </button>
              <button className="button button-primary" type="button" onClick={onCancel}>
                破棄する
              </button>
            </div>
          ) : detailConfirmation && editable && baseline ? (
            <>
              <RecordedCorrectionSummary
                baseline={editable}
                payer={baseline.payer}
                details={detailConfirmation.details}
                preview={detailConfirmation.preview}
                reason={detailConfirmation.reason}
                categories={household.categories}
                memberName={memberName}
              />
              {(error || stale || cancellationApprovalClosed) && (
                <InlineError
                  message={
                    error || (cancellationApprovalClosed ? closedItemCancellation : detailHint)
                  }
                />
              )}
              <div className={styles.actions}>
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending}
                  onClick={() => {
                    setError("");
                    setDetailConfirmation(null);
                  }}
                >
                  戻る
                </button>
                <button
                  className="button button-primary"
                  type="button"
                  disabled={pending || stale || cancellationApprovalClosed}
                  onClick={() => void applyDetails()}
                >
                  {pending
                    ? "保存中…"
                    : detailConfirmation.details.kind === "patch" &&
                        detailConfirmation.details.patch.cancelItemId
                      ? "品目を取り消す"
                      : "訂正する"}
                </button>
              </div>
            </>
          ) : detailBaseline && baseline ? (
            <form
              className={styles.form}
              onSubmit={(event) => {
                event.preventDefault();
                if (canPreviewDetails && detailChanges.patch)
                  void prepareDetails(detailChanges.patch);
              }}
            >
              {timeOnly && !metadataMode ? (
                <fieldset
                  className={styles.detailFields}
                  disabled={pending || stale}
                  aria-label="時刻の訂正"
                >
                  <PurchaseTimeInput
                    label="時刻"
                    value={detail.time ?? recordedDateFields(detailBaseline).time}
                    onChange={(time) => {
                      onDirty();
                      setError("");
                      setDetail({ time });
                    }}
                  />
                </fieldset>
              ) : (
                <RecordedCorrectionFields
                  allowItemReplacement={!metadataMode}
                  metadataOnly={metadataMode}
                  baseline={detailBaseline}
                  payer={baseline.payer}
                  household={household}
                  draft={metadataMode ? metadata : detail}
                  onChange={(update) => {
                    onDirty();
                    setError("");
                    const updateDraft = metadataMode ? setMetadata : setDetail;
                    updateDraft((current) => ({ ...current, ...update }));
                  }}
                  memberName={memberName}
                  disabled={pending || stale}
                />
              )}
              <label>
                訂正理由
                <textarea
                  required
                  rows={2}
                  maxLength={500}
                  value={draft.reason}
                  disabled={pending || stale}
                  onChange={(event) => change({ reason: event.currentTarget.value })}
                />
              </label>
              {error && <InlineError message={error} />}
              <div className={styles.actions}>
                <small className={styles.hint} id={hintId}>
                  {detailHint}
                </small>
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending}
                  onClick={requestClose}
                >
                  キャンセル
                </button>
                <button
                  className="button button-primary"
                  type="submit"
                  aria-describedby={detailHint ? hintId : undefined}
                  disabled={!canPreviewDetails}
                >
                  {pending ? "確認中…" : "確認"}
                </button>
              </div>
            </form>
          ) : confirmation && baseline ? (
            <>
              <dl className={styles.summary}>
                <div>
                  <dt>合計</dt>
                  <dd>
                    {formatYen(baseline.totalYen)}
                    {confirmation.replacementTotalYen !== baseline.totalYen &&
                      ` → ${formatYen(confirmation.replacementTotalYen)}`}
                  </dd>
                </div>
                {confirmation.payer && (
                  <div>
                    <dt>支払元</dt>
                    <dd>
                      {payerLabel(originalPayer)} → {payerLabel(payer)}
                    </dd>
                  </div>
                )}
                {confirmation.memberAllocations && (
                  <div>
                    <dt>訂正後の負担割合</dt>
                    <dd>
                      {confirmation.memberAllocations
                        .map(({ memberId, weight }) => `${memberName(memberId)} ${weight}`)
                        .join(" / ")}
                    </dd>
                  </div>
                )}
                <div>
                  <dt>訂正理由</dt>
                  <dd>{confirmation.reason}</dd>
                </div>
              </dl>
              {(error || stale) && <InlineError message={error || hint} />}
              <div className={styles.actions}>
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending}
                  onClick={() => setConfirmation(null)}
                >
                  戻る
                </button>
                <button
                  className="button button-primary"
                  type="button"
                  disabled={pending || stale}
                  onClick={() => void save()}
                >
                  {pending ? "保存中…" : "訂正する"}
                </button>
              </div>
            </>
          ) : baseline ? (
            <form
              className={styles.form}
              onSubmit={(event) => {
                event.preventDefault();
                if (!canSubmit || !changes) return;
                setError("");
                setConfirmation({
                  ...changes,
                  householdId: household.id,
                  purchaseId: initialPurchase.id,
                  expectedRevision: initialPurchase.revision,
                  reason,
                });
              }}
            >
              <section className={styles.fields} aria-label="会計">
                <div className={styles.amountField}>
                  <label htmlFor={amountId}>訂正後の合計</label>
                  <div className={styles.amount}>
                    <input
                      id={amountId}
                      required
                      value={amount}
                      type="number"
                      min={-MAX_YEN}
                      max={MAX_YEN}
                      step={1}
                      inputMode="numeric"
                      onChange={(event) => change({ amount: event.currentTarget.value })}
                    />
                    <button
                      type="button"
                      className="button button-soft"
                      aria-label="合計の正負を切り替える"
                      onClick={() =>
                        change({
                          amount: amount.startsWith("-") ? amount.slice(1) : `-${amount || "0"}`,
                        })
                      }
                    >
                      ±
                    </button>
                  </div>
                </div>
                <label>
                  支払元
                  <select
                    value={payer}
                    disabled={baseline.payer.kind === "UNKNOWN"}
                    onChange={(event) => change({ payer: event.currentTarget.value })}
                  >
                    {baseline.payer.kind === "UNKNOWN" && <option value="unknown">未確認</option>}
                    {extraPayer && (
                      <option value={originalPayer}>{payerLabel(originalPayer)}</option>
                    )}
                    {household.members.map((member) => (
                      <option
                        key={member.id}
                        value={payerValue({ kind: "MEMBER", memberId: member.id })}
                      >
                        {member.displayName}
                      </option>
                    ))}
                    <option value="shared">共用</option>
                  </select>
                </label>
              </section>
              <fieldset className={styles.allocations}>
                <legend>
                  {baseline.weights || showWeights
                    ? "負担割合"
                    : baseline.memberAmounts
                      ? "負担額"
                      : "負担"}
                </legend>
                {baseline.weights || showWeights ? (
                  <div className={styles.weights}>
                    {household.members.map((member) => (
                      <label key={member.id}>
                        {member.displayName}
                        <input
                          type="number"
                          inputMode="numeric"
                          min={0}
                          max={correctionWeightMax}
                          step={1}
                          value={
                            draft.weights?.[member.id] ??
                            (baseline.weights
                              ? String(
                                  editableWeights.find(({ memberId }) => memberId === member.id)
                                    ?.weight ?? 0,
                                )
                              : "")
                          }
                          onChange={(event) =>
                            change({
                              weights: {
                                ...Object.fromEntries(
                                  editableWeights.map(({ memberId, weight }) => [
                                    memberId,
                                    String(weight),
                                  ]),
                                ),
                                ...draft.weights,
                                [member.id]: event.currentTarget.value,
                              },
                            })
                          }
                        />
                      </label>
                    ))}
                  </div>
                ) : (
                  <>
                    {baseline.memberAmounts && baseline.memberAmounts.length > 0 ? (
                      <dl className={styles.currentShares}>
                        {baseline.memberAmounts.map(({ memberId, amountYen }) => (
                          <div key={memberId}>
                            <dt>{memberName(memberId)}</dt>
                            <dd>{formatYen(amountYen)}</dd>
                          </div>
                        ))}
                      </dl>
                    ) : (
                      <span>今の配分を引き継ぐ</span>
                    )}
                    <button
                      className="text-button"
                      type="button"
                      disabled={baseline.payer.kind === "UNKNOWN"}
                      onClick={() => setShowWeights(true)}
                    >
                      負担割合を指定する
                    </button>
                  </>
                )}
              </fieldset>
              <label>
                訂正理由
                <textarea
                  required
                  rows={2}
                  maxLength={500}
                  value={draft.reason}
                  onChange={(event) => change({ reason: event.currentTarget.value })}
                />
              </label>
              {error && <InlineError message={error} />}
              <div className={styles.actions}>
                <small className={styles.hint} id={hintId}>
                  {hint}
                </small>
                <button className="button button-soft" type="button" onClick={requestClose}>
                  キャンセル
                </button>
                <button
                  className="button button-primary"
                  type="submit"
                  aria-describedby={hint ? hintId : undefined}
                  disabled={!canSubmit}
                >
                  確認
                </button>
              </div>
            </form>
          ) : currentCorrection.isError ? (
            <>
              <InlineError message="現在の会計を取得できませんでした。" />
              <button
                className="button button-soft"
                type="button"
                onClick={() => void currentCorrection.refetch()}
              >
                再試行
              </button>
            </>
          ) : (
            <output>現在の会計を読み込み中…</output>
          )}
          {(cancellableItems.length > 0 || (cancellationClosed && purchase.items.length > 0)) &&
            !discard &&
            !confirmation &&
            !detailConfirmation && (
              <details
                className={`${styles.itemSection} ${styles.itemCancellation}`}
                open={Boolean(itemToCancel) || undefined}
              >
                <summary>品目を取り消す</summary>
                {cancellationClosed ? (
                  <p>{closedItemCancellation}</p>
                ) : (
                  <form
                    className={styles.form}
                    onSubmit={(event) => {
                      event.preventDefault();
                      if (cancellationItem)
                        void prepareDetails({ cancelItemId: cancellationItem.id });
                    }}
                  >
                    <label>
                      取り消す品目
                      <select
                        value={itemToCancel}
                        required
                        disabled={pending || stale}
                        onChange={(event) => {
                          onDirty();
                          setError("");
                          setItemToCancel(event.currentTarget.value);
                        }}
                      >
                        <option value="">選択してください</option>
                        {cancellableItems.map((item) => (
                          <option key={item.id} value={item.id}>
                            {item.name} · {formatYen(item.amountYen)}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      取消理由
                      <textarea
                        required
                        rows={2}
                        maxLength={500}
                        value={draft.reason}
                        disabled={pending || stale}
                        onChange={(event) => change({ reason: event.currentTarget.value })}
                      />
                    </label>
                    {error && cancellationItem && <InlineError message={error} />}
                    <button
                      type="submit"
                      className="button button-soft"
                      disabled={pending || stale}
                    >
                      取消内容を確認
                    </button>
                  </form>
                )}
              </details>
            )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
