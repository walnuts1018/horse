import { Dialog } from "@base-ui/react/dialog";
import { ListPlus } from "lucide-react";
import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import { errorMessage, formatYen } from "../../../shared/lib";
import { documentSourceKinds, sourceKindLabel } from "../../../shared/lib/document-source";
import { InlineError } from "../../../shared/ui";
import {
  observationImportNotice,
  previewObservations,
  registerObservations,
  type ImportRequest,
  type ObservationPreview,
  type ObservationRow,
} from "../api/register-observations";

import styles from "./observation-import-dialog.module.css";

const transactionKinds = [
  ["CARD_PURCHASE", "カード購入"],
  ["PURCHASE_PAYMENT", "支払い"],
  ["RECEIPT_PURCHASE", "レシート購入"],
  ["REFUND", "返金"],
] as const;

const template = [
  "明細ID",
  "種類",
  "店名",
  "日付",
  "日時",
  "金額",
  "取引ID",
  "注文ID",
  "カード末尾4桁",
  "対象期間の開始",
  "対象期間の終了",
  "メモ",
].join(",");
const templateHref = `data:text/csv;charset=utf-8,${encodeURIComponent(`\uFEFF${template}\r\n`)}`;
const timeFormatter = new Intl.DateTimeFormat("ja-JP", {
  dateStyle: "short",
  timeStyle: "medium",
  timeZone: "Asia/Tokyo",
});

type Original = { id: string; name: string; sourceKind: string };

export function ObservationImportDialog({
  householdId,
  document,
  disabled = false,
  onRegistered,
}: {
  householdId: string;
  document?: Original;
  disabled?: boolean;
  onRegistered: (notice: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [bulk, setBulk] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [dirty, setDirty] = useState(false);
  const [readingFile, setReadingFile] = useState(false);
  const [fileName, setFileName] = useState("");
  const [discard, setDiscard] = useState(false);
  const fileRead = useRef(0);
  const dirtyForm = useRef(false);
  const previewTitle = useRef<HTMLHeadingElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const amountSummary = useId();
  const continueButton = useRef<HTMLButtonElement>(null);
  const [sourceText, setSourceText] = useState("");
  const [preview, setPreview] = useState<{
    request: ImportRequest;
    result: ObservationPreview;
  } | null>(null);
  const inFlight = useRef(false);
  const title = useRef<HTMLHeadingElement>(null);

  const viewingPreview = preview !== null;
  const previewAmounts =
    preview?.result.rows.flatMap(({ amountYen }) => (amountYen === null ? [] : [amountYen])) ?? [];
  useEffect(() => {
    if (viewingPreview) previewTitle.current?.focus();
  }, [viewingPreview]);

  useEffect(() => {
    if (discard) continueButton.current?.focus();
  }, [discard]);

  function markDirty() {
    dirtyForm.current = true;
    setDirty(true);
  }

  function close() {
    fileRead.current += 1;
    dirtyForm.current = false;
    setOpen(false);
    setDiscard(false);
  }

  async function readFile(file: File) {
    const read = ++fileRead.current;
    if (file.size > 224 * 1024) {
      setReadingFile(false);
      setError("ファイルが大きすぎます。分けて入力してください。");
      return;
    }
    setReadingFile(true);
    setError("");
    try {
      const text = await file.text();
      if (fileRead.current !== read) return;
      if (!text.trim()) throw new Error("ファイルに明細がありません。");
      setSourceText(text);
      setFileName(file.name);
      markDirty();
    } catch (cause) {
      if (fileRead.current === read) setError(errorMessage(cause));
    } finally {
      if (fileRead.current === read) setReadingFile(false);
    }
  }

  async function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (inFlight.current || readingFile || discard) return;
    setError("");
    inFlight.current = true;
    setPending(true);
    try {
      if (preview) {
        const result = await registerObservations(householdId, preview.request);
        close();
        onRegistered(observationImportNotice(result));
      } else {
        const fields = new FormData(event.currentTarget);
        const read = (field: string) => {
          const value = fields.get(field);
          return typeof value === "string" ? value.trim() : "";
        };
        if (bulk && !sourceText.trim()) throw new Error("明細データを入力してください。");
        if (!read("externalSource")) throw new Error("明細の発行元を入力してください。");
        const request: ImportRequest = {
          sourceKind: read("sourceKind"),
          externalSource: read("externalSource"),
          documentId: document?.id,
          input: bulk
            ? { kind: "delimited", text: sourceText }
            : { kind: "rows", rows: [manualObservation(read)] },
        };
        const result = await previewObservations(householdId, request);
        if (!result.rows.length) throw new Error("登録する明細が見つかりません。");
        setPreview({ request, result });
      }
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending || dirty}
      onOpenChange={(next) => {
        if (inFlight.current) return;
        if (!next) {
          if (discard) setDiscard(false);
          else if (dirtyForm.current) setDiscard(true);
          else close();
          return;
        }
        setOpen(true);
        setBulk(false);
        setDirty(false);
        setDiscard(false);
        setReadingFile(false);
        setFileName("");
        setSourceText("");
        setPreview(null);
        setError("");
      }}
    >
      <Dialog.Trigger type="button" className="button button-soft" disabled={disabled}>
        <ListPlus size={16} aria-hidden="true" /> 明細を登録
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup" initialFocus={title}>
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              明細を登録
            </Dialog.Title>
          </div>
          {discard && (
            <section className={styles.discard} aria-label="入力内容を破棄">
              <p role="alert">入力した明細を破棄しますか？</p>
              <div className="confirm-dialog-actions">
                <button
                  ref={continueButton}
                  className="button button-soft"
                  type="button"
                  onClick={() => {
                    setDiscard(false);
                    requestAnimationFrame(() =>
                      (viewingPreview ? previewTitle.current : title.current)?.focus(),
                    );
                  }}
                >
                  入力を続ける
                </button>
                <button className="button button-danger-outline" type="button" onClick={close}>
                  破棄する
                </button>
              </div>
            </section>
          )}
          {open && (
            <form
              ref={form}
              className={styles.form}
              onSubmit={submit}
              onChange={markDirty}
              aria-busy={pending || readingFile}
            >
              {!preview && document && <p className={styles.origin}>添付: {document.name}</p>}
              <fieldset
                className={styles.fields}
                disabled={pending || discard || preview !== null}
                hidden={preview !== null}
              >
                <legend className="sr-only">読み込む明細</legend>
                <div className={styles.columns}>
                  <label>
                    種別
                    <select name="sourceKind" defaultValue={document?.sourceKind ?? "card"}>
                      {documentSourceKinds.map((key) => (
                        <option key={key} value={key}>
                          {sourceKindLabel(key)}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    明細の発行元
                    <input
                      name="externalSource"
                      placeholder="例: 楽天カード（共用）"
                      maxLength={120}
                      required={!preview}
                    />
                  </label>
                </div>
                <label className={styles.batch}>
                  <input
                    type="checkbox"
                    checked={bulk}
                    onChange={(event) => setBulk(event.target.checked)}
                  />
                  CSVで一括入力
                </label>
                <fieldset className={styles.inputMode} hidden={!bulk} disabled={!bulk}>
                  <legend className="sr-only">明細データ</legend>
                  <div className={styles.tools}>
                    <input
                      aria-label="CSVファイル"
                      type="file"
                      accept=".csv,.tsv,text/csv,text/tab-separated-values"
                      onChange={(event) => {
                        const file = event.currentTarget.files?.[0];
                        event.currentTarget.value = "";
                        if (file) void readFile(file);
                      }}
                    />
                    <a href={templateHref} download="明細.csv">
                      CSVひな形
                    </a>
                  </div>
                  {readingFile && <output>ファイルを読み込み中…</output>}
                  {!readingFile && fileName && (
                    <output className={styles.origin}>{fileName}</output>
                  )}
                  <label>
                    明細データ
                    <textarea
                      rows={6}
                      placeholder="見出しを含めてCSVかスプレッドシートから貼り付け"
                      value={sourceText}
                      onChange={(event) => {
                        fileRead.current += 1;
                        setReadingFile(false);
                        setFileName("");
                        setSourceText(event.target.value);
                      }}
                      autoCapitalize="off"
                      spellCheck={false}
                      required={bulk && !preview}
                    />
                  </label>
                </fieldset>
                <fieldset className={styles.inputMode} hidden={bulk} disabled={bulk}>
                  <legend className="sr-only">明細1件</legend>
                  <ManualFields required={!bulk && preview === null} />
                </fieldset>
              </fieldset>
              {preview && (
                <>
                  <h3
                    ref={previewTitle}
                    id={amountSummary}
                    tabIndex={-1}
                    className={styles.previewSummary}
                  >
                    {preview.result.rows.length}件
                    {previewAmounts.length > 0 &&
                      ` · ${formatYen(previewAmounts.reduce((total, amount) => total + amount, 0))}`}
                    {previewAmounts.length < preview.result.rows.length &&
                      ` · 金額なし${preview.result.rows.length - previewAmounts.length}件`}
                  </h3>
                  <p className={styles.origin}>
                    {sourceKindLabel(preview.request.sourceKind)} · {preview.request.externalSource}
                  </p>
                  <PreviewRows preview={preview.result} />
                </>
              )}
              {error && <InlineError message={error} />}
              <div className="confirm-dialog-actions">
                {preview ? (
                  <button
                    className="button button-soft"
                    type="button"
                    disabled={pending || discard}
                    onClick={() => {
                      setPreview(null);
                      setError("");
                      requestAnimationFrame(() =>
                        form.current
                          ?.querySelector<HTMLInputElement>('[name="externalSource"]')
                          ?.focus(),
                      );
                    }}
                  >
                    編集に戻る
                  </button>
                ) : (
                  <Dialog.Close
                    className="button button-soft"
                    type="button"
                    disabled={pending || discard}
                  >
                    キャンセル
                  </Dialog.Close>
                )}
                <button
                  className="button button-primary"
                  type="submit"
                  disabled={pending || readingFile || discard}
                  aria-describedby={preview ? amountSummary : undefined}
                >
                  {preview
                    ? pending
                      ? "登録中…"
                      : `${preview.result.rows.length}件を登録`
                    : pending
                      ? "確認中…"
                      : "登録内容を確認"}
                </button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function ManualFields({ required }: { required: boolean }) {
  return (
    <>
      <div className={styles.columns}>
        <label>
          明細ID
          <input name="externalLineId" maxLength={200} required={required} />
        </label>
        <label>
          種類
          <select name="transactionKind">
            {transactionKinds.map(([key, label]) => (
              <option key={key} value={key}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <label>
          店名
          <input name="merchant" maxLength={240} />
        </label>
        <label>
          金額(円)
          <input name="amount" type="number" step="1" />
        </label>
        <label>
          日付
          <input name="date" type="date" />
        </label>
        <label>
          時刻
          <input name="time" type="time" step="1" />
        </label>
      </div>
      <details>
        <summary>明細の詳細</summary>
        <div className={styles.columns}>
          <label>
            取引ID
            <input name="transactionId" maxLength={200} />
          </label>
          <label>
            注文ID
            <input name="orderId" maxLength={200} />
          </label>
          <label>
            カード末尾4桁
            <input
              name="cardLast4"
              autoComplete="off"
              inputMode="numeric"
              pattern="[0-9]{4}"
              maxLength={4}
            />
          </label>
          <label>
            対象期間の開始
            <input name="periodStart" type="date" />
          </label>
          <label>
            対象期間の終了
            <input name="periodEnd" type="date" />
          </label>
        </div>
        <label>
          メモ
          <textarea name="description" rows={3} maxLength={1500} />
        </label>
      </details>
    </>
  );
}

function manualObservation(read: (field: string) => string): ObservationRow {
  const id = read("externalLineId");
  if (!id) throw new Error("明細IDを入力してください。");
  const date = read("date");
  const time = read("time");
  if (time && !date) throw new Error("時刻を入力するときは日付も入力してください。");
  const start = read("periodStart");
  const end = read("periodEnd");
  if (Boolean(start) !== Boolean(end))
    throw new Error("対象期間は開始日と終了日の両方を入力してください。");
  if (start && end && start > end) throw new Error("対象期間の終了日を開始日以降にしてください。");
  const amount = read("amount");
  if (amount && !Number.isSafeInteger(Number(amount)))
    throw new Error("金額は整数で入力してください。");
  return {
    external_line_id: id,
    transaction_kind: read("transactionKind"),
    merchant: read("merchant"),
    ...(date && time
      ? { occurred_at: `${date}T${time.length === 5 ? `${time}:00` : time}+09:00` }
      : { occurred_on: date || undefined }),
    ...(start && end ? { source_period: { start, end } } : {}),
    amount_yen: amount === "" ? undefined : Number(amount),
    external_transaction_id: read("transactionId") || undefined,
    external_order_id: read("orderId") || undefined,
    card_last4: read("cardLast4") || undefined,
    description: read("description") || undefined,
  };
}

function PreviewRows({ preview }: { preview: ObservationPreview }) {
  return (
    <ul className={styles.preview} aria-label="登録内容">
      {preview.rows.map((row) => (
        <li key={row.externalLineId}>
          <div>
            <b>{row.merchant || "店名なし"}</b>
            <small>
              {row.externalLineId} ・{" "}
              {transactionKinds.find(([key]) => key === row.transactionKind)?.[1] ??
                row.transactionKind}
            </small>
          </div>
          <div>
            <b>{row.amountYen === null ? "金額なし" : formatYen(row.amountYen)}</b>
            <small>
              {row.occurredAt
                ? timeFormatter.format(new Date(row.occurredAt))
                : (row.occurredOn ?? "日付なし")}
            </small>
          </div>
        </li>
      ))}
    </ul>
  );
}
