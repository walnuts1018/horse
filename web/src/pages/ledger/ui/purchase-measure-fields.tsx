import type { MeasureDraft } from "../model/detail-correction";

import styles from "./purchase-measure-fields.module.css";

export function PurchaseMeasureFields({
  label,
  onChange,
  value,
}: {
  label: string;
  onChange: (value: MeasureDraft) => void;
  value: MeasureDraft;
}) {
  const fields: Array<{
    key: keyof MeasureDraft;
    label: string;
    keyboard: "decimal" | "text" | "numeric";
  }> = [
    { key: "quantity", label: "数量", keyboard: "decimal" },
    { key: "unit", label: "数量単位", keyboard: "text" },
    { key: "printedPrice", label: "印字単価", keyboard: "numeric" },
    { key: "printedBasis", label: "単価の基準量", keyboard: "decimal" },
    { key: "printedUnit", label: "単価の単位", keyboard: "text" },
  ];
  return (
    <div className={styles.inputs}>
      {fields.map(({ key, label: name, keyboard }) => (
        <label key={key}>
          {name}
          <input
            aria-label={label + "の" + name}
            inputMode={keyboard}
            maxLength={keyboard === "text" ? 32 : 64}
            value={value[key]}
            onChange={(event) => onChange({ ...value, [key]: event.currentTarget.value })}
          />
        </label>
      ))}
    </div>
  );
}
