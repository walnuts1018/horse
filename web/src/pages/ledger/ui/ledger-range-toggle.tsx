import { useRef } from "react";

export function LedgerSelectionControls({
  active,
  count,
  unit,
  label = "まとめて選択",
  summary,
  showToggle = true,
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
  summary?: string;
  showToggle?: boolean;
  range: boolean;
  rangeAvailable: boolean;
  busy: boolean;
  onToggle: () => void;
  onToggleRange: () => void;
  onClear: () => void;
}) {
  const modeButton = useRef<HTMLButtonElement>(null);
  const rangeButton = useRef<HTMLButtonElement>(null);
  const clearSelection = () => {
    onClear();
    (rangeButton.current ?? modeButton.current)?.focus({ preventScroll: true });
  };
  return (
    <div className="ledger-selection-controls" data-summary={summary !== undefined || undefined}>
      {(active || summary !== undefined) && (
        <output>
          {active && !busy ? `${count}${unit}を選択中` : (summary ?? `${count}${unit}を選択中`)}
        </output>
      )}
      {showToggle && (
        <button
          ref={modeButton}
          className="text-button ledger-selection-mode"
          type="button"
          disabled={busy}
          onClick={onToggle}
        >
          {active ? "選択を終了" : label}
        </button>
      )}
      {active && (rangeAvailable || count > 0) && (
        <div className="ledger-selection-options">
          {rangeAvailable && (
            <button
              ref={rangeButton}
              className={`button ${range ? "button-outline" : "button-soft"}`}
              type="button"
              aria-pressed={range}
              disabled={busy}
              onClick={onToggleRange}
            >
              範囲選択
            </button>
          )}
          {count > 0 && (
            <button className="text-button" type="button" disabled={busy} onClick={clearSelection}>
              選択解除
            </button>
          )}
        </div>
      )}
    </div>
  );
}
