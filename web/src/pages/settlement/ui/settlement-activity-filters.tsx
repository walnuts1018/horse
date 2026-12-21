import { Dialog } from "@base-ui/react/dialog";
import { ListFilter, X } from "lucide-react";
import { useId, useRef, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import {
  activitySearchActive,
  defaultActivitySearch,
  type ActivitySearch,
} from "../model/settlement-activity";
import {
  formatSettlementYen,
  normalizeSettlementYen,
  parseSettlementYen,
} from "../model/settlement-view";

import styles from "./settlement-activity-filters.module.css";

const displayDate = (date: string) => date.replaceAll("-", "/");

export function SettlementActivityFilters({
  household,
  search,
  onSearch,
}: {
  household: Household;
  search: ActivitySearch;
  onSearch: (filter: ActivitySearch) => void;
}) {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<{ field: "end" | "amount"; text: string } | null>(null);
  const errorId = useId();
  const statusId = useId();
  const title = useRef<HTMLHeadingElement>(null);
  const active = activitySearchActive(search);
  const memberName = (id: string) =>
    household.members.find(({ id: memberId }) => memberId === id)?.displayName ?? "元メンバー";
  const trigger = useRef<HTMLButtonElement>(null);
  const conditions: { label: string; clear: Partial<ActivitySearch> }[] = [];
  if (search.start || search.end) {
    conditions.push({
      label:
        search.start && search.end
          ? `${displayDate(search.start)}〜${displayDate(search.end)}`
          : search.start
            ? `${displayDate(search.start)}以降`
            : `${displayDate(search.end)}まで`,
      clear: { start: "", end: "" },
    });
  }
  if (search.fromMemberId)
    conditions.push({
      label: `${memberName(search.fromMemberId)}から`,
      clear: { fromMemberId: "" },
    });
  if (search.toMemberId)
    conditions.push({ label: `${memberName(search.toMemberId)}へ`, clear: { toMemberId: "" } });
  if (search.amountYen !== null)
    conditions.push({ label: formatSettlementYen(search.amountYen), clear: { amountYen: null } });
  if (!search.includeCancelled)
    conditions.push({ label: "取消済みを除く", clear: { includeCancelled: true } });
  const conditionIds = conditions.map((_, i) => `${statusId}-${i}`);

  function apply(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const invalid = (field: "end" | "amount", text: string) => {
      setError({ field, text });
      const input = form.elements.namedItem(field);
      if (input instanceof HTMLInputElement) input.focus();
    };
    const read = (key: string) => {
      const value = data.get(key);
      return typeof value === "string" ? value : "";
    };
    const start = read("start");
    const end = read("end");
    if (start && end && start > end) {
      invalid("end", "終了日を開始日以降にしてください。");
      return;
    }
    const amount = read("amount").trim();
    const amountYen = amount ? parseSettlementYen(amount) : null;
    if (amount && amountYen === null) {
      invalid("amount", "金額は1円以上の整数で入力してください。");
      return;
    }
    onSearch({
      start,
      end,
      amountYen,
      fromMemberId: read("fromMember"),
      toMemberId: read("toMember"),
      includeCancelled: data.has("includeCancelled"),
    });
    setOpen(false);
  }

  return (
    <>
      <Dialog.Root
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (next) setError(null);
        }}
      >
        <Dialog.Trigger
          ref={trigger}
          type="button"
          className="button button-soft"
          aria-describedby={active ? conditionIds.join(" ") : undefined}
        >
          <ListFilter size={16} aria-hidden="true" /> 絞り込み
          {active && (
            <span className={styles.applied} aria-hidden="true">
              {conditions.length}
            </span>
          )}
        </Dialog.Trigger>
        <Dialog.Portal>
          <Dialog.Backdrop className="dialog-backdrop" />
          <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
            <div className="dialog-header">
              <Dialog.Title ref={title} tabIndex={-1}>
                入出金の絞り込み
              </Dialog.Title>
              <Dialog.Close type="button" className="icon-button" aria-label="閉じる">
                <X size={18} aria-hidden="true" />
              </Dialog.Close>
            </div>
            {open && (
              <form
                onSubmit={apply}
                className={styles.form}
                onInput={(event) => {
                  if (
                    event.target instanceof HTMLInputElement &&
                    (event.target.name === error?.field ||
                      (error?.field === "end" && event.target.name === "start"))
                  ) {
                    setError(null);
                  }
                }}
              >
                <div className={styles.fields}>
                  <label>
                    開始日
                    <input name="start" type="date" defaultValue={search.start} />
                  </label>
                  <label>
                    終了日
                    <input
                      name="end"
                      type="date"
                      defaultValue={search.end}
                      aria-invalid={error?.field === "end"}
                      aria-describedby={error?.field === "end" ? errorId : undefined}
                    />
                  </label>
                  <label>
                    送金元
                    <select name="fromMember" defaultValue={search.fromMemberId}>
                      <option value="">指定なし</option>
                      {household.members.map((member) => (
                        <option key={member.id} value={member.id}>
                          {member.displayName}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    送金先
                    <select name="toMember" defaultValue={search.toMemberId}>
                      <option value="">指定なし</option>
                      {household.members.map((member) => (
                        <option key={member.id} value={member.id}>
                          {member.displayName}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    金額(円)
                    <input
                      name="amount"
                      type="text"
                      inputMode="numeric"
                      defaultValue={search.amountYen ?? ""}
                      aria-invalid={error?.field === "amount"}
                      aria-describedby={error?.field === "amount" ? errorId : undefined}
                      onBlur={(event) => {
                        event.currentTarget.value = normalizeSettlementYen(
                          event.currentTarget.value,
                        );
                      }}
                    />
                  </label>
                </div>
                <label className={styles.cancelled}>
                  <input
                    type="checkbox"
                    name="includeCancelled"
                    defaultChecked={search.includeCancelled}
                  />
                  取消済みを含める
                </label>
                {error && (
                  <div id={errorId} className={styles.fieldError} role="alert">
                    {error.text}
                  </div>
                )}
                <div className="confirm-dialog-actions">
                  {active ? (
                    <button
                      type="button"
                      className="button button-soft"
                      onClick={() => {
                        onSearch(defaultActivitySearch);
                        setOpen(false);
                      }}
                    >
                      絞り込みを解除
                    </button>
                  ) : null}
                  <button type="submit" className="button button-primary">
                    適用
                  </button>
                </div>
              </form>
            )}
          </Dialog.Popup>
        </Dialog.Portal>
      </Dialog.Root>
      {active && (
        <ul className={styles.conditions} aria-label="絞り込み条件">
          {conditions.map(({ label, clear }, i) => (
            <li key={Object.keys(clear).join("-")}>
              <button
                type="button"
                className={styles.condition}
                aria-label={`${label}を解除`}
                onClick={() => {
                  trigger.current?.focus();
                  onSearch({ ...search, ...clear });
                }}
              >
                <span id={conditionIds[i]}>{label}</span>
                <X size={13} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
