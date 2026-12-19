import type { AnalysisSearch } from "../model/analysis-search";
import type { Dimension } from "../model/purchase-analytics";

import { isOneOf } from "../../../shared/lib";
import { parseAnalysisPeriod } from "../model/analysis-search";
import { analysisDimensionLabels } from "./analysis-dimension-labels";

const dimensions: Dimension[] = ["category", "merchant", "item", "pool", "account", "member"];

type Props = {
  annual: boolean;
  annualYear: number;
  currentMonth: string;
  period: NonNullable<AnalysisSearch["period"]>;
  dimension: Dimension;
  update: (update: AnalysisSearch) => void;
};

export function AnalysisControls({
  annual,
  annualYear,
  currentMonth,
  period,
  dimension,
  update,
}: Props) {
  const years = Array.from({ length: 10 }, (_, index) => Number(currentMonth.slice(0, 4)) - index);
  return (
    <div className="page-heading">
      <h1>支出内訳</h1>
      <div className="analysis-controls">
        <label className="select-filter">
          <span>期間</span>
          <select
            value={period}
            onChange={(event) => {
              const nextPeriod = parseAnalysisPeriod(event.currentTarget.value);
              if (nextPeriod !== undefined) {
                update({
                  period: nextPeriod,
                  ...(nextPeriod === "annual" ? { year: annualYear } : {}),
                });
              }
            }}
          >
            <option value="annual">年次</option>
            <option value={1}>1か月</option>
            <option value={3}>3か月</option>
            <option value={6}>6か月</option>
            <option value={12}>12か月</option>
          </select>
        </label>
        {annual && (
          <label className="select-filter">
            <span>年</span>
            <select
              value={annualYear}
              onChange={(event) => update({ year: Number(event.currentTarget.value) })}
            >
              {(years.includes(annualYear) ? years : [...years, annualYear]).map((year) => (
                <option value={year} key={year}>
                  {year}年
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="select-filter">
          <span>集計</span>
          <select
            value={dimension}
            onChange={(event) => {
              if (isOneOf(event.target.value, dimensions)) {
                update({ dimension: event.target.value });
              }
            }}
          >
            {Object.entries(analysisDimensionLabels).map(([value, label]) => (
              <option value={value} key={value}>
                {label}
              </option>
            ))}
          </select>
        </label>
      </div>
    </div>
  );
}
