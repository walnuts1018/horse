import type { ReactNode } from "react";

export function LedgerRangeToggle({
  enabled,
  onToggle,
}: {
  enabled: boolean;
  onToggle: () => void;
}) {
  return (
    <div className="ledger-range-controls">
      <button
        className={`button ${enabled ? "button-primary" : "button-soft"}`}
        type="button"
        aria-pressed={enabled}
        onClick={onToggle}
      >
        範囲選択
      </button>
    </div>
  );
}

export function LedgerSelectionSummary({
  count,
  unit,
  onClear,
  additionalAction,
}: {
  count: number;
  unit: "件" | "品目";
  onClear: () => void;
  additionalAction?: ReactNode;
}) {
  return (
    <section className="panel ledger-bulk-actions" aria-label="選択中の記録">
      <output>
        {count}
        {unit}を選択中
      </output>
      {additionalAction}
      <button className="text-button" type="button" onClick={onClear}>
        選択解除
      </button>
    </section>
  );
}
