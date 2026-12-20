import { Dialog } from "@base-ui/react/dialog";
import { ListFilter } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import type { Household } from "../../../shared/api";

import { InlineError } from "../../../shared/ui";
import {
  activitySearchActive,
  defaultActivitySearch,
  type ActivitySearch,
} from "../model/settlement-activity";
import { parseSettlementYen } from "../model/settlement-view";

import styles from "./settlement-activity-filters.module.css";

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
  const [error, setError] = useState("");
  const title = useRef<HTMLHeadingElement>(null);
  const active = activitySearchActive(search);

  function apply(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const read = (key: string) => {
      const value = data.get(key);
      return typeof value === "string" ? value : "";
    };
    const start = read("start");
    const end = read("end");
    if (start && end && start > end) {
      setError("終了日を開始日以降にしてください。");
      return;
    }
    const amount = read("amount").trim();
    const amountYen = amount ? parseSettlementYen(amount) : null;
    if (amount && (amountYen === null || amountYen <= 0)) {
      setError("金額は1円以上の整数で入力してください。");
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
    <Dialog.Root
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) setError("");
      }}
    >
      <Dialog.Trigger
        type="button"
        className={active ? "button button-primary" : "button button-soft"}
      >
        <ListFilter size={16} aria-hidden="true" /> 絞り込み
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              入出金の絞り込み
            </Dialog.Title>
          </div>
          {open && (
            <form onSubmit={apply} className={styles.form}>
              <div className={styles.fields}>
                <label>
                  開始日
                  <input name="start" type="date" defaultValue={search.start} />
                </label>
                <label>
                  終了日
                  <input name="end" type="date" defaultValue={search.end} />
                </label>
                <label>
                  支払った人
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
                  受け取った人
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
                    type="number"
                    min="1"
                    step="1"
                    defaultValue={search.amountYen ?? ""}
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
              {error && <InlineError message={error} />}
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
                ) : (
                  <Dialog.Close type="button" className="button button-soft">
                    閉じる
                  </Dialog.Close>
                )}
                <button type="submit" className="button button-primary">
                  適用
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
