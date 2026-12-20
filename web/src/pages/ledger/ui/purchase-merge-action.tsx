import { Merge } from "lucide-react";
import { useRef, useState } from "react";

import { householdMemberId, type Household, type Purchase } from "../../../shared/api";
import {
  formatTokyoDate,
  formatTokyoDateTimeLocal,
  formatYen,
  parseTokyoDateTimeLocal,
} from "../../../shared/lib";
import { ConfirmDialog, InlineError } from "../../../shared/ui";
import {
  applyPurchaseMerge,
  previewPurchaseMerge,
  type PurchaseMergeExecution,
} from "../api/purchase-merge";

type Selected = Pick<
  Purchase,
  "id" | "merchant" | "occurredAt" | "revision" | "totalYen" | "reviewStatus" | "status"
>;

function target(purchase: Selected) {
  return { purchase_id: purchase.id, revision: purchase.revision };
}

export function PurchaseMergeAction({
  household,
  selected,
  onApplied,
}: {
  household: Household;
  selected: Selected[];
  onApplied: (purchaseId: string) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const activeRequest = useRef(false);
  const [open, setOpen] = useState(false);
  const [destinationId, setDestinationId] = useState("");
  const [time, setTime] = useState("");
  const [pending, setPending] = useState(false);
  const [execution, setExecution] = useState<PurchaseMergeExecution | null>(null);
  const [error, setError] = useState("");
  const [snapshot, setSnapshot] = useState<Selected[]>([]);
  const current = snapshot.find(({ id }) => id === destinationId);
  const selectionChanged =
    selected.length !== snapshot.length ||
    snapshot.some(
      ({ id, revision }) => !selected.some((row) => row.id === id && row.revision === revision),
    );
  const invalid = snapshot.some(
    ({ status, reviewStatus }) => status !== "POSTED" || reviewStatus !== "CONFIRMED",
  );
  const blocked = selectionChanged
    ? "選択した会計の内容が変わりました。閉じて確認し直してください。"
    : snapshot.length > 50
      ? "一度に統合できる会計は50件までです。"
      : invalid
        ? "確定済みの会計だけを選んでください。"
        : "";

  const start = () => {
    setSnapshot(selected);
    setDestinationId(selected[0]?.id ?? "");
    setTime("");
    setExecution(null);
    setError("");
    setOpen(true);
  };
  const submit = async () => {
    if (activeRequest.current || !current || blocked) return;
    activeRequest.current = true;
    setPending(true);
    setError("");
    try {
      if (execution) {
        const applied = await applyPurchaseMerge(execution);
        setOpen(false);
        onApplied(applied.purchase_id);
      } else {
        const occurredAt = time
          ? parseTokyoDateTimeLocal(`${formatTokyoDate(current.occurredAt)}T${time}`)
          : null;
        if (time && !occurredAt) {
          setError("時刻を確認してください。");
          return;
        }
        setExecution(
          await previewPurchaseMerge({
            household_id: household.id,
            destination: target(current),
            sources: snapshot.filter(({ id }) => id !== current.id).map(target),
            ...(occurredAt ? { occurred_at: occurredAt } : {}),
          }),
        );
      }
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "会計の統合を処理できませんでした。");
    } finally {
      activeRequest.current = false;
      setPending(false);
    }
  };

  return (
    <>
      {selected.length >= 2 && (
        <button ref={trigger} type="button" className="button button-soft" onClick={start}>
          <Merge size={16} aria-hidden="true" />
          会計を統合
        </button>
      )}
      <ConfirmDialog
        open={open}
        onOpenChange={(value) => {
          if (!activeRequest.current) setOpen(value);
        }}
        title="会計の統合"
        description={
          execution
            ? `${snapshot.length}件の会計を1件にします。精算額は変わりません。`
            : "残す会計を選んでください。ほかの会計の品目と根拠を移します。"
        }
        confirmLabel={pending ? "処理中…" : execution ? "統合する" : "統合内容を確認"}
        onConfirm={() => void submit()}
        confirmDisabled={pending || Boolean(blocked) || !current}
        cancelDisabled={pending}
        finalFocus={() => trigger.current}
      >
        {!execution && !blocked && (
          <div>
            <label className="select-filter">
              <span>統合先</span>
              <select
                value={destinationId}
                disabled={pending}
                onChange={(event) => {
                  setDestinationId(event.target.value);
                  setError("");
                }}
              >
                {snapshot.map((purchase, index) => (
                  <option value={purchase.id} key={purchase.id}>
                    {index + 1}. {purchase.merchant || "店舗名なし"} ·{" "}
                    {formatTokyoDate(purchase.occurredAt)} · {formatYen(purchase.totalYen)}
                  </option>
                ))}
              </select>
            </label>
            <label className="select-filter">
              <span>時刻の変更（任意）</span>
              <input
                type="time"
                value={time}
                disabled={pending}
                onChange={(event) => setTime(event.target.value)}
              />
            </label>
          </div>
        )}
        {execution && (
          <div className="purchase-merge-summary">
            <p>
              {current?.merchant || "店舗名なし"} · {formatYen(execution.expected.total_yen)} ·{" "}
              {execution.expected.item_count}品目
            </p>
            <p>
              {execution.expected.date_precision === "DATE_ONLY"
                ? formatTokyoDate(execution.expected.occurred_at)
                : formatTokyoDateTimeLocal(execution.expected.occurred_at).replace("T", " ")}
            </p>
            <ul>
              {Object.entries(execution.expected.member_amounts).map(([id, amount]) => (
                <li key={id}>
                  {household.members.find((member) => member.id === householdMemberId(id))
                    ?.displayName ?? "登録時のメンバー"}
                  ：{formatYen(amount)}
                </li>
              ))}
            </ul>
            {execution.expected.affected_proposal_ids.length > 0 && (
              <p>
                既存の訂正提案{execution.expected.affected_proposal_ids.length}
                件は確認一覧から外れます。履歴には残ります。
              </p>
            )}
          </div>
        )}
        {(blocked || error) && <InlineError message={blocked || error} />}
      </ConfirmDialog>
    </>
  );
}
