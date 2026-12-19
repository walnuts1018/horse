import { expect, test } from "@playwright/test";

test("支出の割合、負の金額、未確認と帳簿の絞り込み", async ({ page }) => {
  await page.goto("/iframe.html?id=画面-支出分析--monthly&viewMode=story");
  await expect(page.getByRole("heading", { name: "分析", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "確定のみ" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  const food = page.getByRole("link", { name: /^食費/ });
  await expect(food).toContainText("75%");
  await expect(food).toContainText("マイナス");
  await expect(food).toHaveAttribute(
    "href",
    /fromMonth=2027-01.*categoryFilter=food.*spendingScope=CONFIRMED/,
  );
  await expect(page.getByRole("link", { name: /^長いカテゴリ/ })).toContainText("25%");
  await expect(page.locator(".spending-stack a[title^='未分類']")).toHaveAttribute(
    "href",
    /fromMonth=2026-12.*categoryFilter=__uncategorized.*spendingScope=CONFIRMED/,
  );
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth),
  ).toBeLessThanOrEqual(0);

  await page.getByRole("button", { name: "未確認を含む" }).click();
  await expect(food).toContainText("60%");
  await expect(page.getByText("品目なしの未確認 1件")).toBeVisible();
  await expect(page.getByRole("link", { name: /^未分類/ })).toHaveAttribute(
    "href",
    /categoryFilter=__uncategorized.*spendingScope=INCLUDING_PENDING/,
  );
  await page.getByRole("button", { name: "前月", exact: true }).click();
  await expect(page.getByText("2026年12月", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: /^未分類/ })).toContainText("—");
  await expect(page.getByRole("link", { name: /^未分類/ })).toContainText("1,200");
  await page.getByRole("button", { name: "翌月", exact: true }).click();
  await expect(page.getByText("2027年1月", { exact: true })).toBeVisible();
});

for (const width of [320, 390, 1280]) {
  test(`凡例の件数が変わってもグラフが移動しない (${width}px)`, async ({ page }) => {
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
    const legend = page.locator("ul.spending-legend");
    expect(await legend.evaluate((node) => node.scrollHeight)).toBeGreaterThan(
      await legend.evaluate((node) => node.clientHeight),
    );
    expect((await donut.boundingBox())?.y).toBe(donutStart?.y);
    expect((await trend.boundingBox())?.y).toBe(trendStart?.y);
    await selectPrevious.click();
    await expect(page.getByText("この月の支出はありません")).toBeVisible();
    expect((await donut.boundingBox())?.y).toBe(donutStart?.y);
    expect((await trend.boundingBox())?.y).toBe(trendStart?.y);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
      width,
    );
  });
}
