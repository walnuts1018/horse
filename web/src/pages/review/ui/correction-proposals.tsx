import { useInfiniteQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import type { Household } from "../../../shared/api";

import { previewedItemMetadata } from "../../../entities/purchase";
import { errorMessage, formatYen } from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  applyCorrectionProposals,
  CORRECTION_BATCH_LIMIT,
  listCorrectionProposals,
  previewCorrectionProposals,
  withdrawCorrectionProposal,
  type CorrectionPreview,
  type CorrectionProposal,
} from "../api/correction-proposals";
import { formatWhen, PreviewDetails, ProposalVersions } from "./correction-proposal-details";

import "./correction-proposals.css";

const statusLabels = {
  pending: "未適用",
  stale: "会計が更新済み",
  applied: "適用済み",
  superseded: "新しい提案に差し替え済み",
};
type Attempt = { impact: CorrectionPreview; rows: CorrectionProposal[] };

export function CorrectionProposalQueue({ household }: { household: Household }) {
  const householdId = household.id;
  const client = useQueryClient();
  const queryKey = ["correction-proposals", householdId] as const;
  const list = useInfiniteQuery({
    queryKey,
    queryFn: ({ pageParam, signal }) => listCorrectionProposals(householdId, pageParam, signal),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.next_cursor,
    retry: false,
  });
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set());
  const [attempt, setAttempt] = useState<Attempt>();
  const [notice, setNotice] = useState("");
  const [withdrawTarget, setWithdrawTarget] = useState<CorrectionProposal>();
  const proposalHeading = useRef<HTMLHeadingElement>(null);
  const withdrawalTrigger = useRef<HTMLButtonElement>(null);
  const previewButton = useRef<HTMLButtonElement>(null);
  const rows = list.data?.pages.flatMap((page) => page.proposals) ?? [];
  const pending = rows.filter(({ status }) => status === "pending");
  const selection = pending.filter(({ id }) => selected.has(id));
  const allSelected = pending.length > 0 && selection.length === pending.length;
  const resetNotice = () => setNotice("");
  const request = useMutation({
    mutationFn: async (snapshot: CorrectionProposal[]) => ({
      impact: await previewCorrectionProposals(
        householdId,
        snapshot.map(({ id }) => id),
      ),
      rows: snapshot,
    }),
    onSuccess: setAttempt,
  });
  const apply = useMutation({
    mutationFn: async (snapshot: Attempt) => {
      if (!snapshot.impact.preview_id || snapshot.impact.conflicts.length) {
        throw new Error("もう一度変更内容を確認してください。");
      }
      await applyCorrectionProposals(
        householdId,
        snapshot.rows.map(({ id }) => id),
        snapshot.impact.preview_id,
      );
      return snapshot.rows.length;
    },
    onSuccess: (count) => {
      setSelected(new Set());
      setNotice(`${count}件の訂正を適用しました。`);
    },
    onSettled: () => {
      setAttempt(undefined);
      void client.invalidateQueries({ queryKey });
    },
  });
  const withdraw = useMutation({
    mutationFn: (snapshot: CorrectionProposal) => withdrawCorrectionProposal(householdId, snapshot),
    onSuccess: async (_, { id }) => {
      setSelected((current) => new Set([...current].filter((selectedId) => selectedId !== id)));
      await client.invalidateQueries({ queryKey });
      setWithdrawTarget(undefined);
      setNotice("訂正提案を取り下げました。");
    },
    onError: () => void client.invalidateQueries({ queryKey }),
  });
  const busy = request.isPending || apply.isPending || withdraw.isPending;
  const itemMetadata = previewedItemMetadata(attempt?.impact, attempt?.rows ?? []);
  const incompleteMetadata = [...itemMetadata.values()].some((changes) => changes === null);
  const ready =
    Boolean(attempt?.impact.preview_id) && !attempt?.impact.conflicts.length && !incompleteMetadata;

  function setOne(id: string, checked: boolean) {
    resetNotice();
    setSelected((current) => {
      const ids = new Set(current);
      if (checked) ids.add(id);
      else ids.delete(id);
      return ids;
    });
  }

  const conflictingIds = new Set(attempt?.impact.conflicts.map(({ proposal_id }) => proposal_id));
  const canExcludeConflicts = attempt?.rows.some(({ id }) => !conflictingIds.has(id));

  const totals = attempt?.impact.changes.reduce(
    (sum, { before_yen, after_yen }) => ({
      before: sum.before + before_yen,
      after: sum.after + after_yen,
    }),
    { before: 0, after: 0 },
  );

  return (
    <section className="correction-proposals" aria-label="訂正提案" aria-busy={list.isPending}>
      <div className="correction-proposal-heading">
        <h2 ref={proposalHeading} tabIndex={-1}>
          訂正提案
        </h2>
        {pending.length > 0 && (
          <button
            type="button"
            className="button button-soft"
            disabled={busy}
            onClick={() => {
              resetNotice();
              setSelected(
                new Set(
                  allSelected ? [] : pending.slice(0, CORRECTION_BATCH_LIMIT).map(({ id }) => id),
                ),
              );
            }}
          >
            {allSelected
              ? "選択を解除"
              : pending.length <= CORRECTION_BATCH_LIMIT
                ? "読み込み済みを選択"
                : "先頭100件を選択"}
          </button>
        )}
      </div>
      {list.isPending && <output>読み込み中…</output>}
      {!list.isPending && !list.isError && rows.length === 0 && <p>訂正提案はありません。</p>}
      {list.isError && (
        <div className="correction-proposal-actions">
          <InlineError message={errorMessage(list.error)} />
          <button type="button" className="button button-soft" onClick={() => void list.refetch()}>
            再読み込み
          </button>
        </div>
      )}
      {pending.length > 0 && (
        <div className="correction-proposal-actions">
          <output>{selection.length}件選択</output>
          <button
            ref={previewButton}
            type="button"
            className="button button-primary"
            disabled={busy || !selection.length}
            onClick={() => {
              resetNotice();
              apply.reset();
              request.mutate(selection);
            }}
          >
            {request.isPending ? "確認中…" : "変更内容を確認"}
          </button>
        </div>
      )}
      {request.isError && <InlineError message={errorMessage(request.error)} />}
      {apply.isError && <InlineError message={errorMessage(apply.error)} />}
      {notice && <output>{notice}</output>}
      {rows.length > 0 && (
        <ul className="correction-proposal-list">
          {rows.map((row) => {
            const rowName = (
              <span className="correction-proposal-row-name">
                <strong>{row.merchant || "店舗名なし"}</strong>
                <small>
                  {formatWhen(row.created_at)} · {statusLabels[row.status]}
                </small>
              </span>
            );
            return (
              <li key={row.id} className="correction-proposal-row">
                <div className="correction-proposal-row-heading">
                  {row.status === "pending" ? (
                    <label>
                      <input
                        type="checkbox"
                        checked={selected.has(row.id)}
                        disabled={
                          busy ||
                          (!selected.has(row.id) && selection.length >= CORRECTION_BATCH_LIMIT)
                        }
                        onChange={(event) => setOne(row.id, event.target.checked)}
                      />
                      {rowName}
                    </label>
                  ) : (
                    rowName
                  )}
                  {row.status !== "applied" && (
                    <button
                      type="button"
                      className="button button-soft"
                      aria-label={`${row.merchant || "店舗名なし"}の訂正提案を取り下げる`}
                      disabled={busy}
                      onClick={(event) => {
                        withdrawalTrigger.current = event.currentTarget;
                        resetNotice();
                        withdraw.reset();
                        setWithdrawTarget(row);
                      }}
                    >
                      取り下げる
                    </button>
                  )}
                </div>
                <ProposalVersions
                  merchant={row.merchant}
                  reason={row.reason}
                  previous={row.previous}
                  proposed={row.proposed}
                  members={household.members}
                  categories={household.categories}
                />
              </li>
            );
          })}
        </ul>
      )}
      {list.hasNextPage && (
        <button
          type="button"
          className="button button-soft"
          disabled={list.isFetchingNextPage}
          onClick={() => void list.fetchNextPage()}
        >
          {list.isFetchingNextPage ? "読み込み中…" : "次の提案を表示"}
        </button>
      )}
      <ConfirmDialog
        open={Boolean(attempt)}
        onOpenChange={(open) => {
          if (!open && !apply.isPending) setAttempt(undefined);
        }}
        title={ready ? `${attempt?.rows.length ?? 0}件の訂正を適用` : "選んだ提案を適用できません"}
        description={
          ready && totals
            ? `会計合計 ${formatYen(totals.before)} → ${formatYen(totals.after)}`
            : incompleteMetadata && !attempt?.impact.conflicts.length
              ? "品目の変更内容を取得できませんでした。提案を選び直してください。"
              : "適用された提案はありません。"
        }
        confirmLabel={apply.isPending ? "適用中…" : "適用する"}
        cancelLabel="戻る"
        confirmDisabled={!ready || apply.isPending}
        cancelDisabled={apply.isPending}
        finalFocus={() =>
          previewButton.current && !previewButton.current.disabled
            ? previewButton.current
            : proposalHeading.current
        }
        onConfirm={() => {
          if (attempt && ready && !apply.isPending) apply.mutate(attempt);
        }}
      >
        {attempt && (
          <PreviewDetails
            impact={attempt.impact}
            rows={attempt.rows}
            members={household.members}
            categories={household.categories}
            itemMetadata={itemMetadata}
            onExcludeConflicts={
              canExcludeConflicts
                ? () => {
                    setSelected(
                      (current) => new Set([...current].filter((id) => !conflictingIds.has(id))),
                    );
                    setAttempt(undefined);
                  }
                : undefined
            }
          />
        )}
      </ConfirmDialog>
      <ConfirmDialog
        open={Boolean(withdrawTarget)}
        onOpenChange={(open) => {
          if (!open && !withdraw.isPending) setWithdrawTarget(undefined);
        }}
        title="訂正提案を取り下げる"
        description={
          withdrawTarget
            ? `${withdrawTarget.merchant || "店舗名なし"} · ${formatWhen(withdrawTarget.created_at)} · ${withdrawTarget.reason}`
            : ""
        }
        confirmLabel={withdraw.isPending ? "取り下げ中…" : "取り下げる"}
        cancelLabel="戻る"
        tone="danger"
        confirmDisabled={withdraw.isPending}
        cancelDisabled={withdraw.isPending}
        finalFocus={() =>
          withdrawalTrigger.current?.isConnected
            ? withdrawalTrigger.current
            : proposalHeading.current
        }
        onConfirm={() => {
          if (withdrawTarget && !withdraw.isPending) withdraw.mutate(withdrawTarget);
        }}
      >
        {withdraw.isError && <InlineError message={errorMessage(withdraw.error)} />}
      </ConfirmDialog>
    </section>
  );
}
