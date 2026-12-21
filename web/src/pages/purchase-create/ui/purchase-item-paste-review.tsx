import { Dialog } from "@base-ui/react/dialog";
import { ClipboardPaste } from "lucide-react";
import { useId, useRef, useState } from "react";

import type { CategoryColors } from "../../../shared/api";
import type { usePurchaseItemPaste } from "../model/use-purchase-item-paste";

import { formatYen } from "../../../shared/lib";
import { CategoryColorLabel } from "../../../shared/ui";
import { pasteCanAppend } from "../model/parse-pasted-purchase-items";

import styles from "./purchase-item-paste-review.module.css";

const previewLimit = 8;

export function PurchaseItemPasteReview({
  open,
  text,
  parsed,
  finalFocus,
  categoryLabel,
  colors,
  onOpenChange,
  setText,
  setColumnExcluded,
  append,
}: Omit<ReturnType<typeof usePurchaseItemPaste>, "onPaste"> & { colors?: CategoryColors }) {
  const source = useRef<HTMLTextAreaElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const reasonId = useId();
  const [showReason, setShowReason] = useState(false);
  const preview = parsed?.kind === "rows" ? parsed : null;
  const itemCount = preview?.items.length ?? 0;
  const amount = preview?.items.reduce((sum, item) => sum + Number(item.amount), 0) ?? 0;
  const canAppend = parsed !== null && pasteCanAppend(parsed);
  const blockedReason = !text.trim()
    ? "表を貼り付けてください。"
    : preview?.extraColumns.some(({ excluded }) => !excluded)
      ? "追加できない列を除外してください。"
      : "追加する品目を確認してください。";

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(value) => {
        if (!value) setShowReason(false);
        onOpenChange(value);
      }}
      disablePointerDismissal={Boolean(text)}
    >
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
                aria-describedby={showReason && !canAppend ? reasonId : undefined}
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
                      {category && (
                        <small>
                          <CategoryColorLabel
                            categoryId={item.categoryId}
                            colors={colors}
                            label={category}
                          />
                        </small>
                      )}
                    </li>
                  );
                })}
                {itemCount > previewLimit && <li>ほか{itemCount - previewLimit}品目</li>}
              </ul>
            )}
          </div>
          {!canAppend && (
            <p id={reasonId} className={showReason ? styles.error : "sr-only"}>
              {blockedReason}
            </p>
          )}
          <div className="confirm-dialog-actions">
            <Dialog.Close className="button button-soft" type="button">
              キャンセル
            </Dialog.Close>
            <button
              type="button"
              className={`button button-primary ${styles.append}`}
              aria-disabled={!canAppend}
              aria-describedby={canAppend ? undefined : reasonId}
              onClick={() => {
                if (!canAppend) {
                  setShowReason(true);
                  source.current?.focus();
                  return;
                }
                setShowReason(false);
                append();
              }}
            >
              {itemCount > 0 ? `${itemCount}品目を追加` : "品目を追加"}
            </button>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
