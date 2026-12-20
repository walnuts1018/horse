import { Dialog } from "@base-ui/react/dialog";
import { useQuery } from "@tanstack/react-query";
import { ClipboardPenLine } from "lucide-react";
import { useMemo, useRef, useState, type SubmitEvent } from "react";

import type { RecordedPayer } from "../model/recorded-purchase-correction";

import {
  applyCorrectionProposals,
  CORRECTION_BATCH_LIMIT,
  previewCorrectionProposals,
  type CorrectionPreview,
} from "../../../entities/purchase";
import { makeIdempotencyKey, type Household, type Purchase } from "../../../shared/api";
import { errorMessage, formatTokyoDate, formatYen } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import {
  createCorrectionBatchDraft,
  readRecordedPurchaseBaseline,
  type CorrectionDetailPatch,
  type EditableCorrectionBaseline,
} from "../api/correct-recorded-purchase";
import {
  correctionDetailChanges,
  recordedDateFields,
  type DetailDraft,
} from "../model/detail-correction";
import { RecordedCorrectionFields } from "./recorded-correction-fields";
import { RecordedCorrectionDetails, RecordedSettlementImpact } from "./recorded-correction-summary";

import styles from "./correct-recorded-purchase-form.module.css";

type Entry = {
  purchaseId: string;
  expectedRevision: number;
  baseline: EditableCorrectionBaseline;
  payer: RecordedPayer;
  draft: DetailDraft;
};

type ChangedEntry = Entry & { patch: CorrectionDetailPatch };
type Approval = {
  rows: ChangedEntry[];
  preview: CorrectionPreview;
  proposalIds: string[];
};

function selectionIdentity(rows: Purchase[]) {
  return JSON.stringify(rows.map(({ id, revision }) => [id, revision]));
}

function purchaseLabel(row: { baseline: EditableCorrectionBaseline }) {
  return `${formatTokyoDate(row.baseline.occurredAt)} ・ ${row.baseline.merchant || "店名なし"}`;
}

export function PurchaseBulkCorrectionsAction({
  household,
  selected,
  onApplied,
}: {
  household: Household;
  selected: Purchase[];
  onApplied: (count: number) => void;
}) {
  const eligible = selected.filter(
    ({ status, reviewStatus }) => status === "POSTED" && reviewStatus === "CONFIRMED",
  );
  const [open, setOpen] = useState(false);
  const [activeId, setActiveId] = useState("");
  const [reason, setReason] = useState("");
  const [entries, setEntries] = useState(new Map<string, Entry>());
  const [approval, setApproval] = useState<Approval | null>(null);
  const [discard, setDiscard] = useState(false);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [openedSelection, setOpenedSelection] = useState("");
  const busy = useRef(false);
  const request = useRef<{ payload: string; key: string }>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const active = eligible.find(({ id }) => id === activeId);
  const baselineResult = useQuery({
    queryKey: ["recorded-purchase-baseline", active?.id, active?.revision],
    queryFn: ({ signal }) => {
      if (!active) throw new Error("会計が選択されていません。");
      return readRecordedPurchaseBaseline(active.id, signal);
    },
    enabled: open && !approval && Boolean(active),
    gcTime: 0,
    retry: false,
  });

  const calculated = useMemo(
    () =>
      [...entries.values()].map((entry) => ({
        ...entry,
        ...correctionDetailChanges(entry.baseline, entry.payer, entry.draft),
      })),
    [entries],
  );
  const rows = calculated.filter((entry): entry is ChangedEntry => Boolean(entry.patch));
  const invalid = calculated.find(({ issue }) => issue);
  const stale =
    open &&
    (openedSelection !== selectionIdentity(eligible) ||
      Boolean(active && baselineResult.data && baselineResult.data.revision !== active.revision));
  const baseline = baselineResult.data;
  const editable = baseline?.editable;
  const detail = entries.get(activeId)?.draft ?? {};
  const memberName = (id: string) =>
    household.members.find((member) => member.id === id)?.displayName ?? "元メンバー";

  if (eligible.length < 2 && !open) return null;

  function update(patch: Partial<DetailDraft>) {
    if (!active || !editable || !baseline || stale) return;
    setError("");
    setEntries((current) => {
      const previous = current.get(active.id);
      return new Map(current).set(active.id, {
        purchaseId: active.id,
        expectedRevision: active.revision,
        baseline: editable,
        payer: baseline.payer,
        draft: { ...previous?.draft, ...patch },
      });
    });
  }

  async function previewChanges(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy.current || stale || invalid || rows.length < 2) return;
    if (!reason.trim()) {
      setError("訂正理由を入力してください。");
      return;
    }
    const corrections = rows.map(({ purchaseId, expectedRevision, patch }) => ({
      purchaseId,
      expectedRevision,
      patch,
    }));
    const trimmed = reason.trim();
    const payload = JSON.stringify({ corrections, reason: trimmed });
    if (request.current?.payload !== payload) {
      request.current = { payload, key: makeIdempotencyKey() };
    }
    setError("");
    busy.current = true;
    setPending(true);
    try {
      const prepared = await createCorrectionBatchDraft({
        householdId: household.id,
        idempotencyKey: request.current.key,
        corrections,
        reason: trimmed,
      });
      if (prepared.kind === "error") {
        const item = prepared.correctionIndex === null ? undefined : rows[prepared.correctionIndex];
        setError(item ? `「${purchaseLabel(item)}」: ${prepared.error}` : prepared.error);
        return;
      }
      const byPurchase = new Map(
        prepared.proposals.map(({ purchase_id, proposal_id }) => [purchase_id, proposal_id]),
      );
      const proposalIds = prepared.proposals.map(({ proposal_id }) => proposal_id);
      if (
        proposalIds.length !== rows.length ||
        new Set(proposalIds).size !== rows.length ||
        rows.some(({ purchaseId }) => !byPurchase.has(purchaseId))
      )
        throw new Error("訂正対象を確認できませんでした。");
      const preview = await previewCorrectionProposals(household.id, proposalIds);
      if (
        !preview.preview_id ||
        preview.conflicts.length ||
        preview.changes.length !== rows.length ||
        new Set(preview.changes.map(({ purchase_id }) => purchase_id)).size !== rows.length ||
        preview.changes.some(
          ({ purchase_id, proposal_ids }) =>
            proposal_ids.length !== 1 || proposal_ids[0] !== byPurchase.get(purchase_id),
        )
      )
        throw new Error("会計が更新されました。帳簿を開き直してください。");
      setApproval({ rows, preview, proposalIds });
      title.current?.focus();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
      busy.current = false;
    }
  }

  async function confirm() {
    if (busy.current || stale || !approval?.preview.preview_id) return;
    busy.current = true;
    setPending(true);
    setError("");
    try {
      await applyCorrectionProposals(
        household.id,
        approval.proposalIds,
        approval.preview.preview_id,
      );
      setOpen(false);
      onApplied(approval.rows.length);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setPending(false);
      busy.current = false;
    }
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending || rows.length > 0}
      onOpenChange={(next) => {
        if (busy.current) return;
        if (!next) {
          if (discard) setDiscard(false);
          else if (approval) setApproval(null);
          else if (entries.size > 0 || reason.trim()) setDiscard(true);
          else setOpen(false);
          return;
        }
        setOpen(true);
        setOpenedSelection(selectionIdentity(eligible));
        setActiveId(eligible[0]?.id ?? "");
        setEntries(new Map());
        setReason("");
        setApproval(null);
        setDiscard(false);
        setError("");
        request.current = null;
      }}
    >
      <Dialog.Trigger type="button" className="button button-soft">
        <ClipboardPenLine size={16} aria-hidden="true" /> 項目をまとめて訂正
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className={`dialog-popup ${styles.popup}`} initialFocus={title}>
          <header className={styles.header}>
            <Dialog.Title ref={title} tabIndex={-1}>
              {discard
                ? "訂正内容を破棄しますか？"
                : approval
                  ? "一括訂正の確認"
                  : "会計の一括訂正"}
            </Dialog.Title>
          </header>
          {stale && (
            <InlineError message="選択した会計が更新されました。帳簿を開き直してください。" />
          )}
          {error && <InlineError message={error} />}
          {discard ? (
            <div className={styles.actions}>
              <button
                className="button button-soft"
                type="button"
                onClick={() => setDiscard(false)}
              >
                編集を続ける
              </button>
              <button
                className="button button-primary"
                type="button"
                onClick={() => setOpen(false)}
              >
                破棄する
              </button>
            </div>
          ) : approval ? (
            <>
              {approval.rows.map((row) => (
                <details
                  key={row.purchaseId}
                  className={styles.itemCard}
                  open={approval.rows.length <= 3}
                >
                  <summary>{purchaseLabel(row)}</summary>
                  <RecordedCorrectionDetails
                    baseline={row.baseline}
                    payer={row.payer}
                    patch={row.patch}
                    change={approval.preview.changes.find(
                      ({ purchase_id }) => purchase_id === row.purchaseId,
                    )}
                    categories={household.categories}
                    memberName={memberName}
                  />
                </details>
              ))}
              <RecordedSettlementImpact preview={approval.preview} />
              <p>訂正理由: {reason.trim()}</p>
              <div className={styles.actions}>
                <button
                  type="button"
                  className="button button-soft"
                  disabled={pending}
                  onClick={() => {
                    setError("");
                    setApproval(null);
                  }}
                >
                  編集に戻る
                </button>
                <button
                  type="button"
                  className="button button-primary"
                  disabled={pending || stale}
                  onClick={() => void confirm()}
                >
                  {pending ? "訂正中…" : `${approval.rows.length}件を訂正する`}
                </button>
              </div>
            </>
          ) : (
            <form className={styles.form} onSubmit={previewChanges}>
              <label>
                編集する会計
                <select
                  value={activeId}
                  disabled={pending || stale}
                  onChange={(event) => setActiveId(event.target.value)}
                >
                  {eligible.map((purchase, i) => (
                    <option key={purchase.id} value={purchase.id}>
                      {i + 1}. {formatTokyoDate(purchase.occurredAt)} ・{" "}
                      {purchase.merchant || "店名なし"} ・ {formatYen(purchase.totalYen)}
                      {rows.some(({ purchaseId }) => purchaseId === purchase.id)
                        ? "（変更あり）"
                        : ""}
                    </option>
                  ))}
                </select>
              </label>
              {baselineResult.isPending && <output>会計を読み込み中…</output>}
              {baselineResult.isError && (
                <>
                  <InlineError message={errorMessage(baselineResult.error)} />
                  <button
                    className="text-button"
                    type="button"
                    onClick={() => void baselineResult.refetch()}
                  >
                    再試行
                  </button>
                </>
              )}
              {baseline && !editable && <p>この会計の項目は一括で訂正できません。</p>}
              {editable &&
                baseline &&
                (editable.timeOnly ? (
                  <label>
                    時刻
                    <input
                      type="time"
                      step={1}
                      value={detail.time ?? recordedDateFields(editable).time}
                      disabled={pending || stale}
                      onChange={(event) => update({ time: event.target.value })}
                    />
                  </label>
                ) : (
                  <RecordedCorrectionFields
                    key={activeId}
                    baseline={editable}
                    payer={baseline.payer}
                    household={household}
                    draft={detail}
                    onChange={update}
                    memberName={memberName}
                    disabled={pending || stale}
                  />
                ))}
              {invalid?.issue && (
                <InlineError message={`「${purchaseLabel(invalid)}」: ${invalid.issue}`} />
              )}
              <label>
                訂正理由
                <input
                  required
                  maxLength={500}
                  value={reason}
                  onChange={(event) => setReason(event.target.value)}
                  readOnly={pending}
                />
              </label>
              <div className={styles.actions}>
                <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                  閉じる
                </Dialog.Close>
                <button
                  className="button button-primary"
                  type="submit"
                  disabled={
                    pending ||
                    stale ||
                    Boolean(invalid) ||
                    rows.length < 2 ||
                    rows.length > CORRECTION_BATCH_LIMIT
                  }
                >
                  {pending
                    ? "確認中…"
                    : rows.length < 2
                      ? "2件以上を編集"
                      : `${rows.length}件の変更を確認`}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
