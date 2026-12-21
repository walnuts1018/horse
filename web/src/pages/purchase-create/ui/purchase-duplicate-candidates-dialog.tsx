import { Dialog } from "@base-ui/react/dialog";
import { Search } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";
import { z } from "zod";

import { errorMessage, formatTokyoDate, formatYen } from "../../../shared/lib";
import { sourceKindLabel } from "../../../shared/lib/document-source";
import { InlineError } from "../../../shared/ui";

import styles from "./purchase-create-page.module.css";

const candidateSchema = z.object({
  kind: z.enum(["purchase", "observation"]),
  uuid: z.string(),
  document_uuid: z.string().nullable(),
  occurred_at: z.string().nullable(),
  merchant: z.string().nullable(),
  amount_yen: z.number().nullable(),
  date_difference_days: z.number().nullable(),
  amount_difference_yen: z.number().nullable(),
  review_status: z.string().nullable(),
  item_count: z.number(),
  items: z.array(z.object({ id: z.string(), name: z.string(), amount_yen: z.number() })),
  evidence: z.array(
    z.object({
      document_uuid: z.string(),
      source_kind: z.string(),
    }),
  ),
});
const responseSchema = z.object({ candidates: z.array(candidateSchema) });
const errorSchema = z.object({ message: z.string() });
type Candidate = z.infer<typeof candidateSchema>;

export function PurchaseDuplicateCandidatesDialog({
  householdId,
  date,
  merchant,
  amount,
}: {
  householdId: string;
  date: string;
  merchant: string;
  amount: number | undefined;
}) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [candidates, setCandidates] = useState<Candidate[] | null>(null);
  const loading = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);

  async function search(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    event.stopPropagation();
    if (loading.current) return;
    const form = new FormData(event.currentTarget);
    const amountYen = Number(form.get("amount"));
    if (!Number.isSafeInteger(amountYen) || amountYen < 0) {
      setError("金額は0円以上の整数で入力してください。");
      return;
    }
    loading.current = true;
    setPending(true);
    setError("");
    setCandidates(null);
    try {
      const response = await fetch(
        `/purchases/duplicate-candidates/${encodeURIComponent(householdId)}`,
        {
          method: "POST",
          credentials: "include",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            date: form.get("date"),
            merchant: form.get("merchant"),
            amount_yen: amountYen,
          }),
        },
      );
      const data: unknown = await response.json().catch(() => null);
      if (!response.ok) {
        const detail = errorSchema.safeParse(data);
        throw new Error(detail.success ? detail.data.message : "候補を読み込めませんでした。");
      }
      setCandidates(responseSchema.parse(data).candidates);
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
          setError("");
          setCandidates(null);
        }
      }}
    >
      <Dialog.Trigger className="button button-soft" type="button">
        <Search size={16} aria-hidden="true" /> 重複を確認
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              重複候補
            </Dialog.Title>
          </div>
          {open && (
            <form aria-label="重複候補の検索" className={styles.duplicateForm} onSubmit={search}>
              <div className={styles.duplicateFields}>
                <label>
                  店名
                  <input
                    name="merchant"
                    required
                    maxLength={200}
                    defaultValue={merchant}
                    readOnly={pending}
                  />
                </label>
                <label>
                  日付
                  <input name="date" type="date" required defaultValue={date} readOnly={pending} />
                </label>
                <label>
                  金額(円)
                  <input
                    name="amount"
                    type="number"
                    required
                    min="0"
                    step="1"
                    defaultValue={amount}
                    readOnly={pending}
                  />
                </label>
              </div>
              {error && <InlineError message={error} />}
              {candidates && candidates.length === 0 && <output>候補はありません</output>}
              {candidates && candidates.length > 0 && (
                <>
                  <output className="sr-only">{candidates.length}件の候補</output>
                  <ul className={styles.duplicateResults} aria-label="重複候補">
                    {candidates.map((candidate) => (
                      <CandidateRow
                        key={`${candidate.kind}-${candidate.uuid}`}
                        candidate={candidate}
                      />
                    ))}
                  </ul>
                </>
              )}
              <div className="confirm-dialog-actions">
                <Dialog.Close className="button button-soft" type="button" disabled={pending}>
                  閉じる
                </Dialog.Close>
                <button className="button button-primary" type="submit" disabled={pending}>
                  {pending ? "検索中…" : "候補を検索"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function CandidateRow({ candidate }: { candidate: Candidate }) {
  const purchase = candidate.kind === "purchase";
  const status = purchase
    ? candidate.review_status === "confirmed"
      ? "確定会計"
      : "未確認会計"
    : "明細";
  const date = candidate.occurred_at ? formatTokyoDate(candidate.occurred_at) : "日付なし";
  const differences = [
    candidate.date_difference_days === 0
      ? "同日"
      : candidate.date_difference_days == null
        ? null
        : `${Math.abs(candidate.date_difference_days)}日違い`,
    candidate.amount_difference_yen === 0
      ? "同額"
      : candidate.amount_difference_yen == null
        ? null
        : `${formatYen(Math.abs(candidate.amount_difference_yen))}差`,
  ].filter(Boolean);
  const sources = [...new Set(candidate.evidence.map(({ document_uuid }) => document_uuid))];
  if (candidate.document_uuid && !sources.includes(candidate.document_uuid)) {
    sources.push(candidate.document_uuid);
  }
  return (
    <li className={styles.duplicateCandidate}>
      <div className={styles.duplicateSummary}>
        <div>
          <b>{candidate.merchant || "店名なし"}</b>
          <small>
            {status} · {date}
          </small>
        </div>
        <div>
          <b className={styles.duplicateAmount}>
            {candidate.amount_yen === null ? "金額なし" : formatYen(candidate.amount_yen)}
          </b>
          {differences.length > 0 && <small>{differences.join(" · ")}</small>}
        </div>
      </div>
      {(candidate.item_count > 0 || sources.length > 0) && (
        <details>
          <summary>
            {[
              candidate.item_count > 0 ? `品目${candidate.item_count}件` : "",
              sources.length > 0 ? `添付${sources.length}件` : "",
            ]
              .filter(Boolean)
              .join(" · ")}
          </summary>
          {candidate.items.map((item) => (
            <div key={item.id} className={styles.duplicateItem}>
              <span>{item.name}</span>
              <span className={styles.duplicateAmount}>{formatYen(item.amount_yen)}</span>
            </div>
          ))}
          {sources.map((id, i) => {
            const evidence = candidate.evidence.find((entry) => entry.document_uuid === id);
            return (
              <div key={id}>
                <a href={`/documents/${encodeURIComponent(id)}/content`} download>
                  {evidence ? sourceKindLabel(evidence.source_kind) : "明細の出典"}
                  {sources.length > 1 ? ` ${i + 1}` : ""}を保存
                </a>
              </div>
            );
          })}
        </details>
      )}
    </li>
  );
}
