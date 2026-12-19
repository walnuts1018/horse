import {
  reviewedPurchaseItems,
  validatePastedPurchaseItem,
  type ParsedPurchaseItemPaste,
} from "../model/parse-pasted-purchase-items";

import styles from "./purchase-item-paste-review.module.css";

export function PurchaseItemPasteReview({
  review,
  onClose,
  onRawTextChange,
  onInvalidRowChange,
  onAdd,
}: {
  review: { rawText: string; parsed: ParsedPurchaseItemPaste };
  onClose: () => void;
  onRawTextChange: (text: string) => void;
  onInvalidRowChange: (index: number, field: "name" | "amount", value: string) => void;
  onAdd: () => void;
}) {
  return (
    <section className={styles.review} aria-label="貼り付けた品目">
      <div className={styles.heading}>
        <b>貼り付けた品目</b>
        <button type="button" className="text-button" onClick={onClose}>
          閉じる
        </button>
      </div>
      {review.parsed.items.length > 0 && (
        <ul className={styles.validItems}>
          {review.parsed.items.map((item) => (
            <li key={item.rowNumber}>
              <span>{item.name}</span>
              <span>¥{new Intl.NumberFormat("ja-JP").format(Number(item.amount))}</span>
            </li>
          ))}
        </ul>
      )}
      {review.parsed.invalidSyntax ? (
        <div className={styles.syntaxError}>
          <label>
            <span>CSV</span>
            <textarea
              value={review.rawText}
              onChange={(event) => onRawTextChange(event.target.value)}
              rows={4}
            />
          </label>
          <span role="alert">引用符を確認してください</span>
        </div>
      ) : (
        review.parsed.invalidRows.map((row, index) => {
          const { name, amount } = validatePastedPurchaseItem(row);
          return (
            <div className={styles.invalidRow} key={row.rowNumber}>
              <span>行{row.rowNumber}</span>
              <label>
                <span>品名</span>
                <input
                  value={row.name}
                  aria-label={`行${row.rowNumber}の品名`}
                  aria-invalid={!name.success}
                  onChange={(event) => onInvalidRowChange(index, "name", event.target.value)}
                />
                {!name.success && <small>240文字以内の品名を入力</small>}
              </label>
              <label>
                <span>金額</span>
                <input
                  inputMode="numeric"
                  value={row.amount}
                  aria-label={`行${row.rowNumber}の金額`}
                  aria-invalid={!amount.success}
                  onChange={(event) => onInvalidRowChange(index, "amount", event.target.value)}
                />
                {!amount.success && <small>1兆円以内の整数を入力</small>}
              </label>
            </div>
          );
        })
      )}
      <button
        type="button"
        className="button button-primary"
        disabled={!reviewedPurchaseItems(review.parsed)}
        onClick={onAdd}
      >
        品目に追加
      </button>
    </section>
  );
}
