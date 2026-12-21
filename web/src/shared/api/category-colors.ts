import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";

import { canonicalRelayId } from "./relay-id";

export const categoryColorPalette = [
  { value: 0, name: "緑", hex: "#4c8c72" },
  { value: 1, name: "黄土", hex: "#c98f4a" },
  { value: 2, name: "青", hex: "#5b74a8" },
  { value: 3, name: "赤茶", hex: "#b86b52" },
  { value: 4, name: "青緑", hex: "#5a949a" },
  { value: 5, name: "グレー", hex: "#8c867c" },
  { value: 6, name: "すみれ", hex: "#8762a5" },
  { value: 7, name: "えんじ", hex: "#a34b70" },
  { value: 8, name: "若草", hex: "#879441" },
  { value: 9, name: "藍", hex: "#534b96" },
  { value: 10, name: "空色", hex: "#3785b0" },
  { value: 11, name: "深緑", hex: "#297b60" },
  { value: 12, name: "桃色", hex: "#bf76a0" },
  { value: 13, name: "赤", hex: "#ac484f" },
  { value: 14, name: "橙", hex: "#cd793d" },
  { value: 15, name: "からし", hex: "#ad932f" },
  { value: 16, name: "オリーブ", hex: "#747945" },
  { value: 17, name: "スレート", hex: "#536678" },
] as const;

export type ChartColor = (typeof categoryColorPalette)[number]["value"];
export type CategoryColors = Readonly<Record<string, ChartColor>>;

const chartColor = z.literal(categoryColorPalette.map(({ value }) => value));
const row = z
  .object({
    category_id: z.string(),
    chart_color: chartColor.nullable(),
    chart_color_index: chartColor.nullable().optional(),
  })
  .transform(({ category_id, chart_color, chart_color_index }) => ({
    category_id: canonicalRelayId("Category", category_id),
    // 旧Web向けのchart_colorは追加色をnullで返すため、全色を返す項目を優先する。
    chart_color: chart_color_index === undefined ? chart_color : chart_color_index,
  }));

const neutral = categoryColorPalette[5].hex;
const automaticColors = categoryColorPalette.filter(({ value }) => value !== 5);

export function resolveCategoryColor(
  categoryId: string | null | undefined,
  override?: ChartColor | null,
) {
  if (override != null) return categoryColorPalette[override].hex;
  if (!categoryId) return neutral;

  // 表示順や月によって既定色が変わらないよう、カテゴリのIDだけで決める。
  const id = canonicalRelayId("Category", categoryId);
  let hash = 0;
  for (const char of id) hash = Math.imul(31, hash) + char.charCodeAt(0);
  return automaticColors[(hash >>> 0) % automaticColors.length]?.hex ?? neutral;
}

export function categoryColorForId(categoryId: string | null | undefined, colors?: CategoryColors) {
  const id = categoryId ? canonicalRelayId("Category", categoryId) : null;
  return resolveCategoryColor(id, id ? colors?.[id] : undefined);
}

const endpoint = (householdId: string) =>
  "/purchases/category-colors/" + encodeURIComponent(householdId);

export function categoryColorQuery(householdId: string, enabled = true) {
  return queryOptions({
    queryKey: ["category-colors", householdId],
    enabled,
    staleTime: 30_000,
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
