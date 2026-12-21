import { Dialog } from "@base-ui/react/dialog";
import { Plus, X } from "lucide-react";
import { useId, useRef } from "react";

import type { Household } from "../../../shared/api";
import type { useSettlementFunding } from "../model/settlement-funding";

import { japanMonth } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import {
  formatSettlementYen,
  normalizeSettlementYen,
  parseSettlementYen,
  settlementPeriodLabel,
} from "../model/settlement-view";

export function SettlementDeposits({
  household,
  funding,
  pending,
  hasPrefill,
}: {
  household: Household;
  funding: ReturnType<typeof useSettlementFunding>;
  pending: boolean;
  hasPrefill: boolean;
}) {
  const title = useRef<HTMLHeadingElement>(null);
  const openedManually = useRef(false);
  const formHintId = useId();
  const retryHintId = useId();
  const formHints = {
    settlement: "精算の読み込みを待ってから記録してください。",
    member: "入金した人を選んでください。",
    retry: "先にこのメンバーの未送信の入金を再試行してください。",
    date: "入金日に今日以前の日付を入力してください。",
    amount: funding.amount
      ? "金額を1円以上の整数で入力してください。"
      : "入金額を入力してください。",
  };
  const formHint =
    !pending && !funding.entryError && funding.formIssue ? formHints[funding.formIssue] : "";
  const retries = household.members.flatMap((member) => {
    const intent = funding.pendingFunding[member.id];
    return intent ? [{ member, intent }] : [];
  });
  const canStart = funding.isOpen && household.members.length > 0;
  const allMembersHaveRetries = retries.length >= household.members.length;
  if (!canStart && !retries.length && !funding.entryOpen) return null;

  return (
    <section className="settlement-deposits" aria-labelledby="settlement-deposits">
      <div className="settlement-deposits-heading">
        <h2 id="settlement-deposits" className="settlement-visually-hidden">
          共用への入金
        </h2>
        <Dialog.Root
          open={funding.entryOpen}
          onOpenChange={(open) => {
            if (!pending) funding.setEntryOpen(open);
          }}
        >
          {canStart && (
            <Dialog.Trigger
              className={hasPrefill ? "button button-soft" : "button button-primary"}
              type="button"
              disabled={pending || allMembersHaveRetries}
              onClick={() => {
                openedManually.current = true;
              }}
              aria-describedby={allMembersHaveRetries ? retryHintId : undefined}
            >
              <Plus size={16} aria-hidden="true" />
              {funding.hasUnsavedFunding
                ? "入金の入力を再開"
                : hasPrefill
                  ? "別の入金を記録"
                  : "入金を記録"}
            </Dialog.Trigger>
          )}
          <Dialog.Portal>
            <Dialog.Backdrop className="dialog-backdrop" />
            <Dialog.Popup
              className="dialog-popup settlement-deposit-dialog"
              initialFocus={title}
              finalFocus={() => {
                const target = openedManually.current ? null : funding.entryTrigger.current;
                openedManually.current = false;
                return target;
              }}
            >
              <div className="dialog-header">
                <Dialog.Title ref={title} tabIndex={-1}>
                  共用への入金
                </Dialog.Title>
                <Dialog.Close
                  className="icon-button"
                  render={<button type="button" aria-label="閉じる" disabled={pending} />}
                >
                  <X size={18} aria-hidden="true" />
                </Dialog.Close>
              </div>
              <form
                className="dialog-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (!pending && funding.canSubmit) void funding.record();
                }}
              >
                <label className="settlement-account-select">
                  <span>入金した人</span>
                  <select
                    value={funding.memberId}
                    disabled={pending}
                    required
                    onChange={(event) =>
                      funding.patchDraft({ memberId: event.currentTarget.value })
                    }
                  >
                    <option value="" disabled>
                      選択してください
                    </option>
                    {household.members.map(({ id, displayName }) => (
                      <option key={id} value={id} disabled={Boolean(funding.pendingFunding[id])}>
                        {displayName}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="settlement-account-select">
                  <span>入金日</span>
                  <input
                    type="date"
                    required
                    max={funding.maxDate}
                    value={funding.date}
                    disabled={pending}
                    onChange={(event) => funding.patchDraft({ date: event.currentTarget.value })}
                  />
                </label>
                <label className="settlement-account-select">
                  <span>入金額（円）</span>
                  <input
                    type="text"
                    inputMode="numeric"
                    required
                    value={funding.amount}
                    aria-invalid={
                      funding.amount !== "" && parseSettlementYen(funding.amount) === null
                    }
                    disabled={pending}
                    onChange={(event) =>
                      funding.patchDraft({
                        amount: normalizeSettlementYen(event.currentTarget.value),
                      })
                    }
                  />
                </label>
                <label className="settlement-account-select">
                  <span>
                    メモ <small>任意</small>
                  </span>
                  <input
                    type="text"
                    maxLength={200}
                    value={funding.description}
                    disabled={pending}
                    onChange={(event) =>
                      funding.patchDraft({ description: event.currentTarget.value })
                    }
                  />
                </label>
                {funding.entryError && <InlineError message={funding.entryError} />}
                <div className="settlement-deposit-submit">
                  <button
                    className="button button-primary"
                    type="submit"
                    disabled={pending || !funding.canSubmit}
                    aria-describedby={formHint ? formHintId : undefined}
                  >
                    {pending ? "記録中…" : "入金を記録"}
                  </button>
                </div>
                <small id={formHintId} className="settlement-action-hint">
                  {formHint}
                </small>
              </form>
            </Dialog.Popup>
          </Dialog.Portal>
        </Dialog.Root>
      </div>
      {canStart && allMembersHaveRetries && (
        <small id={retryHintId} className="settlement-action-hint">
          先に未送信の入金を再試行してください。
        </small>
      )}
      {retries.length > 0 && (
        <ul className="settlement-retries" aria-label="未送信の入金">
          {retries.map(({ member, intent }) => (
            <li key={member.id}>
              <div>
                <b>{member.displayName}</b>
                <span>{settlementPeriodLabel(japanMonth(new Date(intent.input.occurredAt)))}</span>
                {"description" in intent.input && intent.input.description && (
                  <span className="settlement-activity-description">
                    {intent.input.description}
                  </span>
                )}
              </div>
              <b className="settlement-number">{formatSettlementYen(intent.input.amountYen)}</b>
              <button
                className="button button-soft"
                type="button"
                disabled={pending}
                onClick={() => void funding.retry(member.id)}
              >
                入金を再試行
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
