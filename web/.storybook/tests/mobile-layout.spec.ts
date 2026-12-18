import { expect, test } from "@playwright/test";
import { z } from "zod";

const storyIndex = z.object({
  entries: z.record(
    z.string(),
    z.object({
      id: z.string(),
      type: z.string(),
      importPath: z.string(),
    }),
  ),
});

test("全画面のストーリーがスマホ幅で横にはみ出さずに表示される", async ({ page, request }) => {
  const indexResponse = await request.get("/index.json");
  expect(indexResponse.ok()).toBeTruthy();
  const { entries } = storyIndex.parse(await indexResponse.json());
  const screens = Object.values(entries).filter(
    (entry) => entry.type === "story" && entry.importPath.startsWith("./.storybook/stories/"),
  );
  expect(new Set(screens.map((screen) => screen.importPath)).size).toBeGreaterThanOrEqual(9);

  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));

  for (const screen of screens) {
    await test.step(screen.id, async () => {
      errors.length = 0;
      await page.goto(`/iframe.html?id=${encodeURIComponent(screen.id)}&viewMode=story`);
      const root = page.locator("#storybook-root");
      await expect(root.locator(":scope > *").first()).toBeVisible();
      await expect(page.locator(".sb-errordisplay")).toBeHidden();
      if (screen.id.endsWith("--narrow-filters")) {
        await expect(root.getByRole("button", { name: "閉じる", exact: true })).toBeVisible();
      }

      const { contentWidth, viewportWidth } = await page.evaluate(() => ({
        contentWidth: document.documentElement.scrollWidth,
        viewportWidth: document.documentElement.clientWidth,
      }));
      expect.soft(contentWidth).toBeLessThanOrEqual(viewportWidth);
      expect.soft(errors).toEqual([]);
    });
  }
});
