import { Dialog } from "@base-ui/react/dialog";
import { ChevronDown, History } from "lucide-react";
import { useRef, useState } from "react";

import type { Purchase } from "../../../shared/api";

import { PurchaseTimeInput } from "../../../entities/purchase";
import { formatTokyoDate, formatYen } from "../../../shared/lib";

import styles from "./purchase-create-page.module.css";

export function EditPurchaseMerchant({
  merchant,
  recentMerchants,
  onMerchantChange,
}: {
  merchant: string;
  recentMerchants: string[];
  onMerchantChange: (value: string) => void;
}) {
  return (
    <div className="field-group">
      <label htmlFor="merchant">
        店名 <small aria-hidden="true">任意</small>
      </label>
      <input
        id="merchant"
        value={merchant}
        onChange={(event) => onMerchantChange(event.target.value)}
        list="merchant-suggestions"
        autoComplete="off"
      />
      <datalist id="merchant-suggestions">
        {recentMerchants.map((name) => (
          <option key={name} value={name}>
            {name}
          </option>
        ))}
      </datalist>
    </div>
  );
}

export function EditPurchaseDetails({
  occurredAt,
  recentPurchases,
  currentItemCount,
  occurredAtError,
  detailsExpanded,
  onToggleDetails,
  classNames,
  onOccurredAtChange,
  onCopyPurchase,
}: {
  occurredAt: string;
  recentPurchases: Purchase[];
  currentItemCount: number;
  occurredAtError: boolean;
  detailsExpanded: boolean;
  onToggleDetails: () => void;
  classNames: {
    details?: string;
    summary?: string;
    summaryToggle?: string;
    detailsFields?: string;
  };
  onOccurredAtChange: (value: string) => void;
  onCopyPurchase: (purchase: Purchase, mode: "replace" | "append") => void;
}) {
  const [pendingCopy, setPendingCopy] = useState<Purchase | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const queuedCopy = useRef<{ purchase: Purchase; mode: "replace" | "append" }>(null);
  const [referenceDate, setReferenceDate] = useState(Date.now);
  const [day = "", time = ""] = occurredAt.split("T");
  const updateDateTime = (nextDay: string, nextTime: string) =>
    onOccurredAtChange(nextTime ? `${nextDay}T${nextTime}` : nextDay);
  const setDate = (daysAgo: number) => {
    const now = Date.now();
    setReferenceDate(now);
    const date = formatTokyoDate(new Date(now - daysAgo * 86_400_000).toISOString());
    if (date !== day) updateDateTime(date, time);
  };
  const finishCopy = (purchase: Purchase, mode: "replace" | "append") => {
    queuedCopy.current = { purchase, mode };
    setPendingCopy(null);
    setHistoryOpen(false);
  };
  const requestCopy = (purchase: Purchase) => {
    if (currentItemCount > 0) setPendingCopy(purchase);
    else finishCopy(purchase, "replace");
  };
  const today = formatTokyoDate(new Date(referenceDate).toISOString());
  const yesterday = formatTokyoDate(new Date(referenceDate - 86_400_000).toISOString());
  const relativeLabel = day === today ? "今日" : day === yesterday ? "昨日" : day;

  return (
    <section className={`panel purchase-meta-form ${classNames.details}`}>
      <div className={classNames.summary}>
        <button
          className={classNames.summaryToggle}
          type="button"
          aria-expanded={detailsExpanded}
          aria-controls="purchase-details-fields"
          onClick={onToggleDetails}
        >
          <span>購入日時</span>
          <span className={styles.summarySecondary}>
            {relativeLabel || "未設定"}
            {time && ` ${time}`}
          </span>
          <ChevronDown size={16} aria-hidden="true" />
        </button>
      </div>
      <div
        className={classNames.detailsFields}
        hidden={!detailsExpanded}
        id="purchase-details-fields"
      >
        <div className="field-group">
          <label htmlFor="occurred">日付</label>
          <input
            id="occurred"
            type="date"
            value={day}
            aria-invalid={occurredAtError}
            aria-describedby={occurredAtError ? "purchase-occurred-at-error" : undefined}
            onChange={(event) => updateDateTime(event.currentTarget.value, time)}
          />
          {occurredAtError && (
            <small className="entry-error" id="purchase-occurred-at-error" role="alert">
              購入日を確認してください
            </small>
          )}
          <div className="purchase-history-actions" aria-label="日付のクイック選択">
            <button
              className="text-button"
              type="button"
              aria-pressed={day === today}
              onClick={() => setDate(0)}
            >
              今日
            </button>
            <button
              className="text-button"
              type="button"
              aria-pressed={day === yesterday}
              onClick={() => setDate(1)}
            >
              昨日
            </button>
          </div>
        </div>
        <PurchaseTimeInput
          label="時刻（任意）"
          value={time}
          onChange={(nextTime) => updateDateTime(day, nextTime)}
        />
      </div>
      {recentPurchases.length > 0 && (
        <Dialog.Root
          open={historyOpen}
          onOpenChange={(open) => {
            setHistoryOpen(open);
            if (!open) setPendingCopy(null);
          }}
          onOpenChangeComplete={(open) => {
            if (open || !queuedCopy.current) return;
            const { purchase, mode } = queuedCopy.current;
            queuedCopy.current = null;
            onCopyPurchase(purchase, mode);
          }}
        >
          <Dialog.Trigger className="text-button" type="button">
            <History size={16} aria-hidden /> 履歴からコピー
          </Dialog.Trigger>
          <Dialog.Portal>
            <Dialog.Backdrop className="dialog-backdrop" />
            <Dialog.Popup className="panel dialog-popup">
              <div className="dialog-header">
                <Dialog.Title>履歴からコピー</Dialog.Title>
              </div>
              {pendingCopy ? (
                <>
                  <p className={styles.copyDetail}>
                    {pendingCopy.merchant || "店名なし"} · {pendingCopy.items.length}品目
                  </p>
                  <div className="confirm-dialog-actions">
                    <button
                      className="button button-soft"
                      type="button"
                      onClick={() => setPendingCopy(null)}
                    >
                      戻る
                    </button>
                    <button
                      className="button button-soft"
                      type="button"
                      onClick={() => finishCopy(pendingCopy, "replace")}
                    >
                      入力中の{currentItemCount}品目と入れ替え
                    </button>
                    <button
                      className="button button-primary"
                      type="button"
                      onClick={() => finishCopy(pendingCopy, "append")}
                    >
                      品目を追加
                    </button>
                  </div>
                </>
              ) : (
                <ul className={styles.copyHistory}>
                  {recentPurchases.slice(0, 5).map((purchase) => (
                    <li key={purchase.id}>
                      <button type="button" onClick={() => requestCopy(purchase)}>
                        <b>{purchase.merchant || "店名なし"}</b>
                        <span>{formatYen(purchase.totalYen)}</span>
                        <small>
                          {formatTokyoDate(purchase.occurredAt)} · {purchase.items.length}品目
                        </small>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <div className="confirm-dialog-actions">
                <Dialog.Close className="button button-soft" type="button">
                  キャンセル
                </Dialog.Close>
              </div>
            </Dialog.Popup>
          </Dialog.Portal>
        </Dialog.Root>
      )}
    </section>
  );
}
