export function LedgerSelectionControls({
  active,
  count,
  unit,
  label = "まとめて選択",
  range,
  rangeAvailable,
  busy,
  onToggle,
  onToggleRange,
  onClear,
}: {
  active: boolean;
  count: number;
  unit: "件" | "品目";
  label?: string;
  range: boolean;
  rangeAvailable: boolean;
  busy: boolean;
  onToggle: () => void;
  onToggleRange: () => void;
  onClear: () => void;
}) {
  return (
    <div className="ledger-selection-controls">
      {active && (
        <output>
          {count}
          {unit}を選択中
        </output>
      )}
      <button
        className="text-button ledger-selection-mode"
        type="button"
        disabled={busy}
        onClick={onToggle}
      >
        {active ? "選択を終了" : label}
      </button>
      {active && (rangeAvailable || count > 0) && (
        <div className="ledger-selection-options">
          {rangeAvailable && (
            <button
              className={`button ${range ? "button-primary" : "button-soft"}`}
              type="button"
              aria-pressed={range}
              disabled={busy}
              onClick={onToggleRange}
            >
              範囲選択
            </button>
          )}
          {count > 0 && (
            <button className="text-button" type="button" disabled={busy} onClick={onClear}>
              選択解除
            </button>
          )}
        </div>
      )}
    </div>
  );
}
