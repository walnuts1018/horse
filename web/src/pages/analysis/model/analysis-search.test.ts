import { describe, expect, it } from "vitest";

import { parseAnalysisSearch } from "./analysis-search";

describe("分析画面のURL", () => {
  it("年次の品目別印字単価を復元する", () => {
    const search = { dimension: "item", period: "annual", year: 2025, price: "printed" };
    expect(parseAnalysisSearch(search)).toEqual(search);
  });

  it("ホームから開いた月をURLから復元する", () => {
    expect(parseAnalysisSearch({ period: "1", month: "2026-12" })).toEqual({
      period: 1,
      month: "2026-12",
    });
    expect(parseAnalysisSearch({ period: 1, month: "2026-13" })).toEqual({ period: 1 });
    expect(parseAnalysisSearch({ period: 3, month: "2026-12" })).toEqual({ period: 3 });
  });

  it("不正な値を除外し、有効な期間を維持する", () => {
    expect(
      parseAnalysisSearch({ dimension: "unknown", period: 3, year: 2026.5, price: ["effective"] }),
    ).toEqual({ period: 3 });
  });
});
