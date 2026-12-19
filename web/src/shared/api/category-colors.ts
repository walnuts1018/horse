import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";

const indices = [0, 1, 2, 3, 4, 5] as const;
const chartColor = z.literal(indices);
export type ChartColor = (typeof indices)[number];

export const categoryColors = ["緑", "黄土", "青", "赤茶", "青緑", "グレー"] as const;

const row = z.object({ category_id: z.string(), chart_color: chartColor.nullable() });

const endpoint = (householdId: string) =>
  "/purchases/category-colors/" + encodeURIComponent(householdId);

export function categoryColorQuery(householdId: string, enabled = true) {
  return queryOptions({
    queryKey: ["category-colors", householdId],
    enabled,
    queryFn: async ({ signal }) => {
      const response = await fetch(endpoint(householdId), { signal });
      if (!response.ok) throw new Error("カテゴリの色を読み込めませんでした。");
      const result: unknown = await response.json();
      const colors: Record<string, ChartColor> = {};
      for (const entry of z.object({ colors: z.array(row) }).parse(result).colors) {
        if (entry.chart_color !== null) colors[entry.category_id] = entry.chart_color;
      }
      return colors;
    },
  });
}

export async function changeCategoryColor(
  householdId: string,
  id: string,
  color: ChartColor | null,
) {
  const response = await fetch(endpoint(householdId), {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ category_id: id, chart_color: color }),
  });
  if (!response.ok) throw new Error("カテゴリの色を保存できませんでした。");
  const result: unknown = await response.json();
  return row.parse(result);
}

export function parseChartColor(value: string): ChartColor | null {
  return indices.find((index) => String(index) === value) ?? null;
}
