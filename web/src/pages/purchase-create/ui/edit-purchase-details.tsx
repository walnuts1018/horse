import { ChevronDown } from "lucide-react";
import { useState, type ReactNode } from "react";

import type { Purchase } from "../../../shared/api";

import { PurchaseTimeInput } from "../../../entities/purchase";
import { formatTokyoDate, formatYen } from "../../../shared/lib";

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
      <label htmlFor="merchant">店名</label>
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
  summary,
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
  summary: ReactNode;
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
  const [day = "", time = ""] = occurredAt.split("T");
  const updateDateTime = (nextDay: string, nextTime: string) =>
    onOccurredAtChange(nextTime ? `${nextDay}T${nextTime}` : nextDay);
  const setDate = (daysAgo: number) => {
    const date = formatTokyoDate(new Date(Date.now() - daysAgo * 86_400_000).toISOString());
    updateDateTime(date, time);
  };
  const requestCopy = (purchase: Purchase) => {
    if (currentItemCount > 0) setPendingCopy(purchase);
    else {
      setPendingCopy(null);
      onCopyPurchase(purchase, "replace");
    }
  };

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
          <span>
            {recentPurchases.length ? "購入日時・履歴" : "購入日時"}
            {summary}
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
            <button className="text-button" type="button" onClick={() => setDate(0)}>
              今日
            </button>
            <button className="text-button" type="button" onClick={() => setDate(1)}>
              昨日
            </button>
          </div>
        </div>
        <PurchaseTimeInput
          label="時刻（任意）"
          value={time}
          onChange={(nextTime) => updateDateTime(day, nextTime)}
        />
        {recentPurchases.length > 0 && (
          <div className="field-group purchase-copy-section">
            <span>履歴からコピー</span>
            <div className="purchase-history-actions">
              {recentPurchases.slice(0, 5).map((purchase) => (
                <button
                  className="text-button"
                  type="button"
                  key={purchase.id}
                  onClick={() => requestCopy(purchase)}
                >
                  {purchase.merchant || "店名未入力"} ·{" "}
                  {new Date(purchase.occurredAt).toLocaleDateString("ja-JP")} ·{" "}
                  {formatYen(purchase.totalYen)}
                </button>
              ))}
            </div>
            {pendingCopy && (
              <fieldset className="purchase-copy-choice">
                <legend>{currentItemCount}品目をどうしますか</legend>
                <button
                  className="button button-soft"
                  type="button"
                  onClick={() => {
                    onCopyPurchase(pendingCopy, "replace");
                    setPendingCopy(null);
                  }}
                >
                  置き換える
                </button>
                <button
                  className="button button-primary"
                  type="button"
                  onClick={() => {
                    onCopyPurchase(pendingCopy, "append");
                    setPendingCopy(null);
                  }}
                >
                  追加する
                </button>
                <button className="text-button" type="button" onClick={() => setPendingCopy(null)}>
                  取消
                </button>
              </fieldset>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
