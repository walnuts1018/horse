import { Dialog } from "@base-ui/react/dialog";
import { useEffect, useRef, useState, type SubmitEvent } from "react";

import type { Household, Purchase, PurchaseItem } from "../../../shared/api";

import { categoryOptions } from "../../../entities/household";
import {
  applyCorrectionProposals,
  CORRECTION_BATCH_LIMIT,
  CorrectionPreviewConflict,
  ItemMetadataDetails,
  previewCorrectionProposals,
  previewItemMetadataChanges,
  type PurchaseItemMetadataChange,
  type CorrectionPreview,
} from "../../../entities/purchase";
import { canonicalRelayId, makeIdempotencyKey } from "../../../shared/api";
import { errorMessage, formatTokyoDate } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import {
  createCorrectionBatchDraft,
  type DraftFieldCorrection,
} from "../api/correct-recorded-purchase";
import { RecordedSettlementImpact } from "./recorded-correction-summary";

import styles from "./correct-recorded-purchase-form.module.css";

type Row = { purchase: Purchase; item: PurchaseItem };
type Preview = {
  result: CorrectionPreview;
  proposalIds: string[];
  previewId: string;
  groups: Array<{ purchase: Purchase; changes: PurchaseItemMetadataChange[] }>;
  count: number;
};

function categoryKey(id: string | null) {
  return id === null ? null : canonicalRelayId("Category", id);
}

function selectionKey(rows: Row[]) {
  return JSON.stringify(
    rows.map(({ purchase, item }) => [item.id, purchase.revision, item.revision]),
  );
}

function previewPreservesSettlement(preview: CorrectionPreview) {
  const after = new Map(preview.settlement_after.map((member) => [member.member_id, member]));
  return (
    preview.shared_before_yen === preview.shared_after_yen &&
    preview.unknown_before_yen === preview.unknown_after_yen &&
    preview.settlement_before.length === after.size &&
    preview.settlement_before.every((before) => {
      const next = after.get(before.member_id);
      return (
        next?.amount_yen === before.amount_yen &&
        next.burden_yen === before.burden_yen &&
        next.personal_payments_yen === before.personal_payments_yen
      );
    })
  );
}

export function LedgerRecordedCategoryAction({
  household,
  rows,
  disabled,
  pending,
  setPending,
  onSaved,
  refresh,
}: {
  household: Household;
  rows: Row[];
  disabled: boolean;
  pending: boolean;
  setPending: (pending: boolean) => void;
  onSaved: (count: number) => void | Promise<void>;
  refresh: () => void | Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [category, setCategory] = useState<string>();
  const [originalSelection, setOriginalSelection] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [error, setError] = useState("");
  const [applyFailure, setApplyFailure] = useState<"conflict" | "unknown" | null>(null);
  const pendingRef = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);
  const reloadButton = useRef<HTMLButtonElement>(null);
  const request = useRef<{ payload: string; key: string }>(null);

  const categories = categoryOptions(household.categories);
  const categoryId = category === "" ? null : category;
  const changes = rows.filter(
    ({ item }) => categoryId !== undefined && (item.categoryId ?? null) !== categoryId,
  );
  const stale = open && originalSelection !== selectionKey(rows);
  const reloadRequired = applyFailure === "conflict" || (stale && applyFailure !== "unknown");
  const blocked = pending || disabled || reloadRequired;
  const cannotPrepare = blocked || !changes.length || changes.length > CORRECTION_BATCH_LIMIT;
  useEffect(() => {
    if (open && reloadRequired && !pending) reloadButton.current?.focus();
  }, [open, reloadRequired, pending]);

  function openChange(next: boolean) {
    if (pendingRef.current) return;
    if (next) {
      setOriginalSelection(selectionKey(rows));
      setCategory(undefined);
      setApplyFailure(null);
      setError("");
      setPreview(null);
      request.current = null;
    }
    setOpen(next);
  }

  async function prepare(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (cannotPrepare || pendingRef.current || categoryId === undefined) return;
    const byPurchase = new Map<
      string,
      { purchase: Purchase; edits: Array<{ id: string; categoryId: string | null }> }
    >();
    for (const { purchase, item } of changes) {
      let group = byPurchase.get(purchase.id);
      if (!group) {
        group = { purchase, edits: [] };
        byPurchase.set(purchase.id, group);
      }
      group.edits.push({ id: item.id, categoryId });
    }
    const corrections: DraftFieldCorrection[] = Array.from(
      byPurchase.values(),
      ({ purchase, edits }) => ({
        purchaseId: purchase.id,
        expectedRevision: purchase.revision,
        patch: { itemMetadata: edits },
      }),
    );
    const payload = JSON.stringify(corrections);
    if (request.current?.payload !== payload)
      request.current = { payload, key: makeIdempotencyKey() };
    setError("");
    pendingRef.current = true;
    setPending(true);
    try {
      const prepared = await createCorrectionBatchDraft({
        householdId: household.id,
        reason: "帳簿でカテゴリを一括変更",
        idempotencyKey: request.current.key,
        corrections,
      });
      if (prepared.kind === "error") {
        const failed =
          prepared.correctionIndex === null ? null : corrections[prepared.correctionIndex];
        const failedPurchase =
          failed && rows.find(({ purchase }) => purchase.id === failed.purchaseId)?.purchase;
        const message = failedPurchase
          ? `${formatTokyoDate(failedPurchase.occurredAt)} ${failedPurchase.merchant || "店名なし"}: ${prepared.error}`
          : prepared.error;
        if (prepared.conflict) {
          setError(message);
          setApplyFailure("conflict");
          return;
        }
        throw new Error(message);
      }
      const proposals = new Map(
        prepared.proposals.map(({ purchase_id, proposal_id }) => [purchase_id, proposal_id]),
      );
      const proposalIds = Array.from(proposals.values());
      if (
        proposals.size !== byPurchase.size ||
        byPurchase.size !== new Set(proposalIds).size ||
        corrections.some(({ purchaseId }) => !proposals.has(purchaseId))
      ) {
        throw new Error("訂正対象を確認できませんでした。");
      }
      const result = await previewCorrectionProposals(household.id, proposalIds);
      if (
        !result.preview_id ||
        result.conflicts.length ||
        result.changes.length !== proposals.size ||
        new Set(result.changes.map(({ purchase_id }) => purchase_id)).size !== proposals.size ||
        result.changes.some(
          ({ purchase_id, proposal_ids }) =>
            proposal_ids.length !== 1 || proposal_ids[0] !== proposals.get(purchase_id),
        )
      ) {
        throw new CorrectionPreviewConflict();
      }
      if (
        result.changes.some(({ before_yen, after_yen }) => before_yen !== after_yen) ||
        !previewPreservesSettlement(result)
      ) {
        throw new Error("精算額が変わるため、カテゴリを一括変更できません。");
      }
      const groups = result.changes.map((change) => {
        const group = byPurchase.get(change.purchase_id);
        const edits = group && previewItemMetadataChanges(change, group.edits);
        if (
          !group ||
          !edits ||
          edits.length !== group.edits.length ||
          edits.some(
            ({ category: changeCategory }) =>
              !changeCategory || categoryKey(changeCategory.after) !== categoryKey(categoryId),
          )
        ) {
          throw new Error("品目のカテゴリを確認できませんでした。帳簿を更新してください。");
        }
        return { purchase: group.purchase, changes: edits };
      });
      setPreview({
        result,
        proposalIds,
        previewId: result.preview_id,
        groups,
        count: changes.length,
      });
      title.current?.focus();
    } catch (cause) {
      if (cause instanceof CorrectionPreviewConflict) setApplyFailure("conflict");
      else setError(errorMessage(cause));
    } finally {
      pendingRef.current = false;
      setPending(false);
    }
  }

  async function apply() {
    if (blocked || pendingRef.current || !preview) return;
    pendingRef.current = true;
    setPending(true);
    setError("");
    try {
      const applied = await applyCorrectionProposals(
        household.id,
        preview.proposalIds,
        preview.previewId,
      ).then(
        () => true,
        (cause: unknown) => {
          setApplyFailure(cause instanceof CorrectionPreviewConflict ? "conflict" : "unknown");
          return false;
        },
      );
      if (!applied) return;
      setOpen(false);
      await onSaved(preview.count);
    } finally {
      pendingRef.current = false;
      setPending(false);
    }
  }

  async function reload() {
    if (pendingRef.current) return;
    pendingRef.current = true;
    setPending(true);
    setError("");
    try {
      await refresh();
      setOpen(false);
    } catch {
      setError("帳簿を更新できませんでした。時間をおいて再試行してください。");
    } finally {
      pendingRef.current = false;
      setPending(false);
    }
  }

  const label = (id: string | null | undefined) =>
    id ? (categories.find((entry) => entry.id === id)?.label ?? "削除されたカテゴリ") : "未分類";

  return (
    <Dialog.Root
      open={open}
      onOpenChange={openChange}
      disablePointerDismissal={pending || Boolean(preview)}
    >
      <Dialog.Trigger className="button button-soft" type="button" disabled={disabled || pending}>
        カテゴリを変更
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className={`dialog-popup ${styles.popup}`} initialFocus={title}>
          <header className={styles.header}>
            <Dialog.Title ref={title} tabIndex={-1}>
              {reloadRequired
                ? "帳簿の更新"
                : preview
                  ? "カテゴリ変更の確認"
                  : "カテゴリの一括変更"}
            </Dialog.Title>
          </header>
          {!reloadRequired && error && <InlineError message={error} />}
          {reloadRequired ? (
            <>
              <InlineError
                message={
                  error ||
                  "会計が更新されたか、確認の期限が切れました。帳簿を更新して選び直してください。"
                }
              />
              <div className="confirm-dialog-actions">
                <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                  閉じる
                </Dialog.Close>
                <button
                  ref={reloadButton}
                  className="button button-primary"
                  type="button"
                  disabled={pending}
                  onClick={() => void reload()}
                >
                  {pending ? "更新中…" : "帳簿を更新"}
                </button>
              </div>
            </>
          ) : preview ? (
            <>
              {applyFailure === "unknown" && (
                <InlineError message="変更結果を確認できませんでした。同じ変更を再送しても二重に適用されません。" />
              )}
              <p>
                {preview.count}品目を「{label(categoryId)}」に変更
              </p>
              {preview.groups.map(({ purchase, changes: metadata }) => (
                <details
                  className={styles.itemCard}
                  key={purchase.id}
                  open={preview.groups.length < 4}
                >
                  <summary>
                    {formatTokyoDate(purchase.occurredAt)} {purchase.merchant || "店名なし"} ·{" "}
                    {metadata.length}品目
                  </summary>
                  <ItemMetadataDetails changes={metadata} categories={categories} />
                </details>
              ))}
              <RecordedSettlementImpact preview={preview.result} />
              <div className="confirm-dialog-actions">
                <button
                  className="button button-soft"
                  type="button"
                  disabled={pending}
                  onClick={() => {
                    if (applyFailure === "unknown") {
                      void reload();
                      return;
                    }
                    setPreview(null);
                    setError("");
                  }}
                >
                  {applyFailure === "unknown" ? "帳簿を更新" : "戻る"}
                </button>
                <button
                  className="button button-primary"
                  type="button"
                  disabled={blocked}
                  onClick={() => void apply()}
                >
                  {pending
                    ? "変更中…"
                    : applyFailure === "unknown"
                      ? "同じ変更を再送"
                      : `${preview.count}品目を変更する`}
                </button>
              </div>
            </>
          ) : (
            <form className={styles.form} onSubmit={prepare}>
              <label>
                変更後のカテゴリ
                <select
                  value={category ?? "__unset"}
                  onChange={(event) => {
                    setCategory(event.target.value === "__unset" ? undefined : event.target.value);
                    setError("");
                  }}
                  disabled={blocked}
                >
                  <option value="__unset">選択する</option>
                  <option value="">未分類</option>
                  {categories
                    .filter(({ archived }) => !archived)
                    .map(({ id, label: name }) => (
                      <option key={id} value={id}>
                        {name}
                      </option>
                    ))}
                </select>
              </label>
              {category !== undefined && (
                <output>
                  {changes.length
                    ? `${changes.length}品目が変更対象`
                    : "選んだ品目はすでにこのカテゴリです。"}
                </output>
              )}
              <div className="confirm-dialog-actions">
                <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button className="button button-primary" type="submit" disabled={cannotPrepare}>
                  {pending ? "確認中…" : "変更を確認"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
