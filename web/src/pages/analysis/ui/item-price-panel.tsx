import { useEffect, useId, useMemo, useState, type ReactNode } from "react";
import { fetchQuery, useRelayEnvironment } from "react-relay";

import type { AnalysisPurchasePriceObservationsQuery } from "../../../shared/api";

import { isOneOf } from "../../../shared/lib";
import { analysisPurchasePriceObservationsQuery } from "../api/operations";
import { yen } from "../model/format-yen";
import {
  formatExactYen,
  itemPriceSeries,
  topPriceItemIDs,
  type AnalyticsRow,
  type ItemMetric,
  type ItemPriceObservation,
} from "../model/purchase-analytics";

import styles from "./item-price-panel.module.css";

const metrics = ["amount", "effective", "printed"] as const;

function formatPrice(value: string) {
  const [numerator = "0", denominator] = value.split("/");
  return denominator ? formatExactYen(numerator, denominator) : yen(Number(value));
}

type UnitPriceResult =
  | { kind: "ready"; observations: readonly ItemPriceObservation[] }
  | { kind: "error" };

type PriceScope = { householdId: string; from: string; to: string };

export function ItemPricePanel({
  householdId,
  from,
  to,
  rows,
  itemMetric,
  setItemMetric,
  renderItemName = (name) => name,
}: PriceScope & {
  rows: ReadonlyMap<string, AnalyticsRow>;
  itemMetric: ItemMetric;
  setItemMetric: (metric: ItemMetric) => void;
  renderItemName?: (name: string) => ReactNode;
}) {
  const headingId = useId();
  const itemIds = useMemo(() => topPriceItemIDs(rows.values()), [rows]);
  const items = itemIds.flatMap((id) => {
    const item = rows.get(id);
    return item ? [item] : [];
  });

  return (
    <section className={`panel analysis-price-panel ${styles.panel}`} aria-labelledby={headingId}>
      <div className="panel-heading">
        <h2 id={headingId}>品目別の価格</h2>
        {items.length > 0 && (
          <label className={styles.metricFilter}>
            <span>比較する価格</span>
            <select
              value={itemMetric}
              onChange={(event) => {
                if (isOneOf(event.target.value, metrics)) setItemMetric(event.target.value);
              }}
            >
              <option value="amount">平均購入額</option>
              <option value="effective">実効単価</option>
              <option value="printed">印字単価</option>
            </select>
          </label>
        )}
      </div>
      {items.length === 0 ? (
        <p className={styles.message}>この期間に比較できる品目はありません。</p>
      ) : itemMetric === "amount" ? (
        <table className={styles.table}>
          <caption>支出額上位5品目</caption>
          <thead>
            <tr>
              <th scope="col">品目</th>
              <th scope="col">平均購入額</th>
              <th scope="col">記録数</th>
            </tr>
          </thead>
          <tbody>
            {items.map(({ id, name, amount, count }) => (
              <tr key={id}>
                <th scope="row">{renderItemName(name)}</th>
                <td>{yen(Math.round(amount / Math.max(1, count)))}</td>
                <td>{count}件</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <UnitPriceResults
          key={JSON.stringify([householdId, from, to, itemIds])}
          householdId={householdId}
          from={from}
          to={to}
          itemIds={itemIds}
          items={items}
          metric={itemMetric}
          renderItemName={renderItemName}
        />
      )}
    </section>
  );
}

function UnitPriceResults({
  householdId,
  from,
  to,
  itemIds,
  items,
  metric,
  renderItemName,
}: PriceScope & {
  itemIds: string[];
  items: AnalyticsRow[];
  metric: Exclude<ItemMetric, "amount">;
  renderItemName: (name: string) => ReactNode;
}) {
  const environment = useRelayEnvironment();
  const [{ attempt, result }, setRequest] = useState<{
    attempt: number;
    result: UnitPriceResult | null;
  }>({ attempt: 0, result: null });
  useEffect(() => {
    const settle = (outcome: UnitPriceResult) => {
      setRequest((current) =>
        current.attempt === attempt ? { attempt, result: outcome } : current,
      );
    };
    const subscription = fetchQuery<AnalysisPurchasePriceObservationsQuery>(
      environment,
      analysisPurchasePriceObservationsQuery,
      { householdId, from, to, itemIds },
    ).subscribe({
      next: (data) => settle({ kind: "ready", observations: data.purchasePriceObservations }),
      error: () => settle({ kind: "error" }),
    });
    return () => subscription.unsubscribe();
  }, [attempt, environment, from, householdId, itemIds, to]);

  if (!result) return <output className={styles.loading}>単価を取得中…</output>;
  if (result.kind === "error") {
    return (
      <div>
        <p className={styles.message} role="alert">
          単価を取得できませんでした。
        </p>
        <button
          className="button button-outline"
          type="button"
          onClick={() => setRequest((current) => ({ attempt: current.attempt + 1, result: null }))}
        >
          単価を再取得
        </button>
      </div>
    );
  }

  return (
    <table className={styles.table}>
      <caption>支出額上位5品目</caption>
      <thead>
        <tr>
          <th scope="col">品目</th>
          <th scope="col">初回</th>
          <th scope="col">最新</th>
        </tr>
      </thead>
      {items.map(({ id, name }) => {
        const { series, unknownCount } = itemPriceSeries(result.observations, id, metric);
        return (
          <tbody key={id}>
            {series.map(({ label, points }) => {
              const first = points[0];
              const latest = points.at(-1);
              if (!first || !latest) return null;
              return (
                <tr key={label}>
                  <th scope="row">
                    {renderItemName(name)}
                    <small>
                      {label}・{points.length}件
                    </small>
                  </th>
                  <td>{formatPrice(first.value)}</td>
                  <td>{formatPrice(latest.value)}</td>
                </tr>
              );
            })}
            {(unknownCount > 0 || series.length === 0) && (
              <tr>
                <th scope="row">{renderItemName(name)}</th>
                <td colSpan={2} className={styles.note}>
                  {unknownCount > 0 ? `単価不明 ${unknownCount}件` : "単価の記録なし"}
                </td>
              </tr>
            )}
          </tbody>
        );
      })}
    </table>
  );
}
