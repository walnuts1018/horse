import { useId, useRef } from "react";

import styles from "./purchase-time-input.module.css";

export function PurchaseTimeInput({
  label,
  value,
  onChange,
  showLabel = true,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  showLabel?: boolean;
}) {
  const id = useId();
  const group = useRef<HTMLFieldSetElement>(null);
  return (
    <fieldset
      ref={group}
      className={`field-group ${styles.group}`}
      aria-label={`${label}の入力`}
      tabIndex={-1}
      data-edit-focus={value === "" ? "" : undefined}
    >
      {showLabel && <label htmlFor={id}>{label}</label>}
      <input
        id={id}
        aria-label={showLabel ? undefined : label}
        type="time"
        step={1}
        value={value}
        onChange={(event) => onChange(event.currentTarget.value)}
      />
      {value && (
        <button
          className={`text-button ${styles.clear}`}
          type="button"
          onClick={() => {
            group.current?.focus();
            onChange("");
          }}
        >
          時刻を消す
        </button>
      )}
    </fieldset>
  );
}
