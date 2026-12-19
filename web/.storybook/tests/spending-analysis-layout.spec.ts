import { expect, test } from "@playwright/test";

test("凡例の件数が変わってもグラフが移動しない", async ({ page, viewport }) => {
  if (!viewport) throw new Error("The chart layout test requires a viewport");
  const { width } = viewport;
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/iframe.html?id=画面-支出分析--category-density&viewMode=story");
  const selectPrevious = page.getByRole("button", { name: "前月", exact: true });
  await expect(page.getByText("2027年1月", { exact: true })).toBeVisible();
  const donut = page.locator(".spending-donut");
  const trend = page.locator(".spending-card").nth(1);
  await page.evaluate(() => document.fonts.ready);
  const [donutStart, trendStart] = await Promise.all([donut.boundingBox(), trend.boundingBox()]);
  const fill = await page
    .locator(".spending-donut-segment")
    .first()
    .evaluate((element) => getComputedStyle(element).stroke);
  const bar = await page
    .locator(".spending-stack-positive a[title^='食費']")
    .evaluate((element) => getComputedStyle(element).backgroundColor);
  const legendColor = await page
    .getByRole("link", { name: /^食費/ })
    .locator(".spending-swatch")
    .evaluate((element) => getComputedStyle(element).backgroundColor);
  expect(fill).toBe(bar);
  expect(fill).toBe(legendColor);
  await selectPrevious.click();
  await expect(page.getByText("2026年12月", { exact: true })).toBeVisible();
  const legend = page.locator(".spending-legend-summary");
  await expect(legend.getByRole("link")).toHaveCount(width < 384 ? 2 : width < 672 ? 3 : 4);
  expect(await legend.evaluate((node) => node.scrollHeight)).toBeLessThanOrEqual(
    await legend.evaluate((node) => node.clientHeight),
  );
  expect((await donut.boundingBox())?.y).toBe(donutStart?.y);
  expect((await trend.boundingBox())?.y).toBe(trendStart?.y);
  await page.getByRole("button", { name: "すべてのカテゴリ" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("link", { name: /^カテゴリ12/ })).toHaveAttribute(
    "href",
    /fromMonth=2026-12.*categoryFilter=sample-12.*spendingScope=CONFIRMED/,
  );
  await page.keyboard.press("Escape");
  await selectPrevious.click();
  await expect(page.getByText("この月の支出はありません")).toBeVisible();
  expect((await donut.boundingBox())?.y).toBe(donutStart?.y);
  expect((await trend.boundingBox())?.y).toBe(trendStart?.y);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    width,
  );
});
