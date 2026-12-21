import { Dialog } from "@base-ui/react/dialog";
import { Calculator } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";
import { z } from "zod";

import { errorMessage, formatYen } from "../../../shared/lib";
import { documentSourceKinds, sourceKindLabel } from "../../../shared/lib/document-source";
import { InlineError } from "../../../shared/ui";

import styles from "./review-impact-dialog.module.css";

const result = z.object({
  count: z.number().int(),
  total_yen: z.number().int(),
  known_payer_effect: z.object({
    members: z.array(
      z.object({
        member_id: z.string(),
        member_name: z.string().nullable(),
        net_yen: z.number().int(),
      }),
    ),
    shared_carry_yen: z.number().int(),
  }),
  unknown_payer_yen: z.number().int(),
  missing_burden_count: z.number().int(),
});

type Summary = z.infer<typeof result>;
const reasons = [
  ["unknown_payer", "支払い元が未確認"],
  ["missing_burden", "負担が未設定"],
  ["needs_review", "確認が必要"],
  ["no_items", "品目なし"],
  ["uncategorized_items", "カテゴリ未設定"],
] as const;

const signed = (amount: number) => `${amount > 0 ? "+" : ""}${formatYen(amount)}`;
const settlementDirection = (amount: number) =>
  `${amount > 0 ? "受け取り" : "支払い"}方向に${formatYen(Math.abs(amount))}`;

export function ReviewImpactDialog({ householdId }: { householdId: string }) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [summary, setSummary] = useState<Summary | null>(null);
  const loading = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);

  async function calculate(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (loading.current) return;
    const fields = new FormData(event.currentTarget);
    const read = (key: string) => {
      const value = fields.get(key);
      return typeof value === "string" ? value.trim() : "";
    };
    const number = (key: string) => (read(key) === "" ? undefined : Number(read(key)));
    const min = number("minimum");
    const max = number("maximum");
    setError("");
    setSummary(null);
    if ([min, max].some((amount) => amount !== undefined && !Number.isSafeInteger(amount))) {
      setError("金額は整数で入力してください。");
      return;
    }
    if (min !== undefined && max !== undefined && max < min) {
      setError("上限額を下限額以上にしてください。");
      return;
    }
    loading.current = true;
    setPending(true);
    try {
      const response = await fetch(
        `/purchases/pending-summary/${encodeURIComponent(householdId)}`,
        {
          method: "POST",
          credentials: "include",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            merchant: read("merchant") || undefined,
            source_kind: read("source") || undefined,
            reason: read("reason") || undefined,
            minimum_amount_yen: min,
            maximum_amount_yen: max,
          }),
        },
      );
      if (response.status === 400) throw new Error("店名と金額の条件を確認してください。");
      if (!response.ok) throw new Error("精算への影響を計算できませんでした。");
      setSummary(result.parse(await response.json()));
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      loading.current = false;
      setPending(false);
    }
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending}
      onOpenChange={(next) => {
        if (loading.current) return;
        setOpen(next);
        if (next) {
          setSummary(null);
          setError("");
        }
      }}
    >
      <Dialog.Trigger className="text-button review-secondary-action" type="button">
        <Calculator size={16} aria-hidden="true" /> 精算への影響
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              未確認分の精算への影響
            </Dialog.Title>
          </div>
          {open && (
            <form className={styles.form} onSubmit={calculate}>
              <fieldset
                className={styles.filters}
                disabled={pending}
                onChange={() => {
                  setSummary(null);
                  setError("");
                }}
              >
                <legend className="sr-only">未確認の絞り込み条件</legend>
                <label>
                  店名
                  <input name="merchant" maxLength={200} />
                </label>
                <label>
                  入力元
                  <select name="source">
                    <option value="">指定なし</option>
                    {documentSourceKinds.map((kind) => (
                      <option key={kind} value={kind}>
                        {sourceKindLabel(kind)}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  未確認の理由
                  <select name="reason">
                    <option value="">指定なし</option>
                    {reasons.map(([key, label]) => (
                      <option key={key} value={key}>
                        {label}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  下限額(円)
                  <input name="minimum" type="number" step="1" />
                </label>
                <label>
                  上限額(円)
                  <input name="maximum" type="number" step="1" />
                </label>
              </fieldset>
              {error && <InlineError message={error} />}
              {summary && <Impact summary={summary} />}
              <div className="confirm-dialog-actions">
                <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                  閉じる
                </Dialog.Close>
                <button className="button button-primary" type="submit" disabled={pending}>
                  {pending ? "計算中…" : "計算する"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Impact({ summary }: { summary: Summary }) {
  const members = summary.known_payer_effect.members.filter(({ net_yen }) => net_yen !== 0);
  const shared = summary.known_payer_effect.shared_carry_yen;
  return (
    <section className={styles.result} aria-label="精算影響の計算結果" aria-live="polite">
      <div className={styles.line}>
        <span>対象</span>
        <b>
          {summary.count}件 · {formatYen(summary.total_yen)}
        </b>
      </div>
      {summary.count === 0 && <p>条件に合う取引はありません</p>}
      {summary.count > 0 && members.length === 0 && shared === 0 && (
        <p>支払い元が分かっている取引による精算額の変化はありません</p>
      )}
      {(members.length > 0 || shared !== 0) && (
        <dl aria-label="精算の差引額の変化">
          {members.map((member) => (
            <div className={styles.line} key={member.member_id}>
              <dt>{member.member_name ?? "元メンバー"}</dt>
              <dd>{settlementDirection(member.net_yen)}</dd>
            </div>
          ))}
          {shared !== 0 && (
            <div className={styles.line}>
              <dt>共用口座の残り</dt>
              <dd>{signed(shared)}</dd>
            </div>
          )}
        </dl>
      )}
      {summary.unknown_payer_yen !== 0 && (
        <div className={styles.line}>
          <span>支払い元未確認の金額</span>
          <span>{formatYen(summary.unknown_payer_yen)}</span>
        </div>
      )}
      {summary.missing_burden_count > 0 && (
        <div className={styles.line}>
          <span>負担が未設定</span>
          <span>{summary.missing_burden_count}件</span>
        </div>
      )}
    </section>
  );
}
