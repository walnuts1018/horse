import { ChevronLeft, ChevronRight } from "lucide-react";

const periodFormat = /^(?!0000)(\d{4})-(0[1-9]|1[0-2])$/;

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
      <input
        type="month"
        aria-label="精算期間"
        value={period}
        onChange={(event) => {
          const value = event.currentTarget.value;
          if (periodFormat.test(value)) onChange(value);
        }}
      />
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
