import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import { categoryColorForId, categoryColorQuery, categoryColorPalette } from "./category-colors";
import { canonicalRelayId } from "./relay-id";

describe("カテゴリ色", () => {
  it("旧APIの色を維持し、新APIの追加色と自動色への切替を優先する", async () => {
    const categoryId = "00000000-0000-0000-0000-000000000002";
    const relayId = canonicalRelayId("Category", categoryId);
    const fetchMock = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      Response.json({
        colors: [
          { category_id: "old", chart_color: 0 },
          { category_id: relayId, chart_color: null, chart_color_index: 12 },
          { category_id: "reset", chart_color: 1, chart_color_index: null },
        ],
      }),
    );
    try {
      const result = await new QueryClient().query(categoryColorQuery("household"));
      expect(result).toEqual({ old: 0, [relayId]: 12 });
      expect(categoryColorForId("old", result)).toBe("#4c8c72");
      expect(categoryColorForId(categoryId, result)).toBe(categoryColorPalette[12].hex);
      expect(categoryColorForId(categoryId, result)).toBe(categoryColorForId(relayId, result));
      expect(categoryColorForId(categoryId)).toBe(categoryColorForId(relayId));
    } finally {
      fetchMock.mockRestore();
    }
  });
});
