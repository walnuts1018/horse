import { Dialog } from "@base-ui/react/dialog";
import { ClipboardPaste } from "lucide-react";
import { useRef } from "react";

import type { usePurchaseItemPaste } from "../model/use-purchase-item-paste";

import { formatYen } from "../../../shared/lib";
import { pasteCanAppend } from "../model/parse-pasted-purchase-items";

import styles from "./purchase-item-paste-review.module.css";

const previewLimit = 8;

export function PurchaseItemPasteReview({
  open,
  text,
  parsed,
  finalFocus,
  categoryLabel,
  onOpenChange,
  setText,
  setColumnExcluded,
  append,
}: Omit<ReturnType<typeof usePurchaseItemPaste>, "onPaste">) {
  const source = useRef<HTMLTextAreaElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const preview = parsed?.kind === "rows" ? parsed : null;
  const itemCount = preview?.items.length ?? 0;
  const amount = preview?.items.reduce((sum, item) => sum + Number(item.amount), 0) ?? 0;

  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange} disablePointerDismissal={Boolean(text)}>
      <Dialog.Trigger
        type="button"
        className={`button button-soft ${styles.trigger}`}
        aria-label="品目を貼り付け"
      >
        <ClipboardPaste size={16} aria-hidden />
        <span>貼り付け</span>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup
          className="panel dialog-popup"
          initialFocus={() => (text ? title.current : source.current)}
          finalFocus={finalFocus}
        >
          <div className="dialog-header">
            <Dialog.Title ref={title} tabIndex={-1}>
              品目を貼り付け
            </Dialog.Title>
          </div>
          <div className={styles.content}>
            <label className={styles.source}>
              コピーした表
              <textarea
                ref={source}
                rows={4}
                wrap="off"
                value={text}
                onChange={(event) => setText(event.target.value)}
                placeholder={"品名\t金額\tカテゴリ\n牛乳\t248\t食費"}
                autoCapitalize="off"
                spellCheck={false}
              />
            </label>
            {parsed?.kind === "invalid-format" && (
              <p className={styles.error} role="alert">
                {parsed.message}
              </p>
            )}
            {preview && preview.extraColumns.length > 0 && (
              <div className={styles.extraColumns}>
                <span>追加できない列</span>
                {preview.extraColumns.map(({ column, heading, firstRow, excluded }) => (
                  <div key={column} className={styles.extraColumn}>
                    <span>
                      列{column + 1}
                      {heading ? `「${heading}」` : ""} · 行{firstRow}から
                    </span>
                    <button
                      type="button"
                      className="button button-soft"
                      aria-label={`列${column + 1}を${excluded ? "戻す" : "除外"}`}
                      onClick={() => setColumnExcluded(column, !excluded)}
                    >
                      {excluded ? "除外を戻す" : "除外"}
                    </button>
                  </div>
                ))}
              </div>
            )}
            {preview && preview.errors.length > 0 && (
              <output>
                <span className={styles.errors}>
                  {preview.errors.slice(0, previewLimit).map(({ row, column, message }) => (
                    <span key={`${row}:${column}`}>
                      行{row}・列{column + 1}: {message}
                    </span>
                  ))}
                </span>
                {preview.errors.length > previewLimit && (
                  <span className={styles.additionalErrors}>
                    ほか{preview.errors.length - previewLimit}箇所
                  </span>
                )}
              </output>
            )}
            <output className={styles.total}>
              {itemCount > 0 && (
                <>
                  {itemCount}品目 <b>{formatYen(amount)}</b>
                </>
              )}
            </output>
            {preview && itemCount > 0 && (
              <ul className={styles.items} aria-label="追加する品目">
                {preview.items.slice(0, previewLimit).map((item) => {
                  const category = categoryLabel(item);
                  return (
                    <li key={item.rowNumber}>
                      <span>{item.name}</span>
                      <span className={styles.amount}>{formatYen(Number(item.amount))}</span>
                      {category && <small>{category}</small>}
                    </li>
                  );
                })}
                {itemCount > previewLimit && <li>ほか{itemCount - previewLimit}品目</li>}
              </ul>
            )}
          </div>
          <div className="confirm-dialog-actions">
            <Dialog.Close className="button button-soft" type="button">
              キャンセル
            </Dialog.Close>
            <button
              type="button"
              className="button button-primary"
              disabled={!parsed || !pasteCanAppend(parsed)}
              onClick={append}
            >
              {itemCount > 0 ? `${itemCount}品目を追加` : "品目を追加"}
            </button>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
