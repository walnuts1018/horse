import { ChevronLeft, ChevronRight } from "lucide-react";
import { useState } from "react";

const periodFormat = /^(?!0000)(\d{4})-(0[1-9]|1[0-2])$/;
const months = Array.from({ length: 12 }, (_, i) => String(i + 1).padStart(2, "0"));

function shiftPeriod(period: string, amount: number) {
  const match = periodFormat.exec(period);
  if (!match) return period;

  const monthIndex = Number(match[2]) - 1 + amount;
  const year = Number(match[1]) + Math.floor(monthIndex / 12);
  const month = (((monthIndex % 12) + 12) % 12) + 1;
  const next = `${String(year).padStart(4, "0")}-${String(month).padStart(2, "0")}`;
  return periodFormat.test(next) ? next : period;
}

export function SettlementPeriodPicker({
  period,
  onChange,
}: {
  period: string;
  onChange: (period: string) => void;
}) {
  const [draftYear, setDraftYear] = useState<{ period: string; value: string } | null>(null);
  const [, year = "", month = "01"] = periodFormat.exec(period) ?? [];
  const yearInput = draftYear?.period === period ? draftYear.value : year;
  const commitYear = () => {
    setDraftYear(null);
    const selection = `${yearInput}-${month}`;
    if (periodFormat.test(selection) && selection !== period) onChange(selection);
  };

  const previous = shiftPeriod(period, -1);
  const next = shiftPeriod(period, 1);
  return (
    <div className="period-picker">
      <button
        className="period-picker-nav"
        type="button"
        aria-label="前の月"
        disabled={previous === period}
        onClick={() => onChange(previous)}
      >
        <ChevronLeft size={15} />
      </button>
      <span className="period-picker-year">
        <input
          type="text"
          inputMode="numeric"
          maxLength={4}
          aria-label="年"
          value={yearInput}
          onChange={(event) => {
            setDraftYear({ period, value: event.currentTarget.value.normalize("NFKC") });
          }}
          onBlur={commitYear}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              event.currentTarget.blur();
            } else if (event.key === "Escape") {
              setDraftYear(null);
            }
          }}
        />
        <span aria-hidden="true">年</span>
      </span>
      <select
        aria-label="月"
        value={month}
        disabled={!year}
        onChange={(event) => onChange(`${year}-${event.currentTarget.value}`)}
      >
        {months.map((value) => (
          <option key={value} value={value}>
            {Number(value)}月
          </option>
        ))}
      </select>
      <button
        className="period-picker-nav"
        type="button"
        aria-label="次の月"
        disabled={next === period}
        onClick={() => onChange(next)}
      >
        <ChevronRight size={15} />
      </button>
    </div>
  );
}
