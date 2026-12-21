import { expect, test, type Locator } from "@playwright/test";

const documentTop = (locator: Locator) =>
  locator.evaluate((element) => element.getBoundingClientRect().top + window.scrollY);

test("凡例の件数が変わってもグラフが移動しない", async ({ page, viewport }) => {
  if (!viewport) throw new Error("The chart layout test requires a viewport");
  const { width } = viewport;
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/iframe.html?id=画面-支出分析--category-density&viewMode=story");
  const selectPrevious = page.getByRole("button", { name: "前月", exact: true });
  await expect(
    page.getByRole("button", { name: "表示する月を選ぶ（2027年1月）", exact: true }),
  ).toBeVisible();
  const donut = page.locator(".spending-donut");
  const trend = page.locator(".spending-card").nth(1);
  await page.evaluate(() => document.fonts.ready);
  const chartPositions = () => Promise.all([documentTop(donut), documentTop(trend)]);
  const initialPositions = await chartPositions();
  const fill = await page
    .locator(".spending-donut-segment")
    .first()
    .evaluate((element) => getComputedStyle(element).stroke);
  const bar = await page
    .locator(".spending-stack-positive .spending-stack-link[title^='食費']")
    .evaluate((element) =>
      element.parentElement ? getComputedStyle(element.parentElement).backgroundColor : "",
    );
  const legendColor = await page
    .getByRole("link", { name: /^食費/ })
    .locator(".spending-swatch")
    .evaluate((element) => getComputedStyle(element).backgroundColor);
  expect(fill).toBe("rgb(191, 118, 160)");
  expect(fill).toBe(bar);
  expect(fill).toBe(legendColor);
  const foodBarLink = page.locator(".spending-stack-positive .spending-stack-link[title^='食費']");
  if (width >= 672) {
    await expect(foodBarLink).toBeVisible();
    await expect(foodBarLink).toHaveAttribute("href", /fromMonth=2027-01.*categoryFilter=food/);
  } else {
    await expect(foodBarLink).toBeHidden();
  }
  await selectPrevious.click();
  await expect(
    page.getByRole("button", { name: "表示する月を選ぶ（2026年12月）", exact: true }),
  ).toBeVisible();
  const legend = page.locator(".spending-legend-summary");
  await expect(legend.getByRole("link")).toHaveCount(width < 384 ? 2 : width < 672 ? 3 : 4);
  expect(await legend.evaluate((node) => node.scrollHeight)).toBeLessThanOrEqual(
    await legend.evaluate((node) => node.clientHeight),
  );
  expect(await chartPositions()).toEqual(initialPositions);
  await page
    .getByRole("button", { name: /^2026年12月のカテゴリ/ })
    .click({ position: { x: 15, y: 30 } });
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("link", { name: /^個人のカテゴリ12/ })).toHaveAttribute(
    "href",
    /fromMonth=2026-12.*categoryFilter=sample-12.*spendingScope=CONFIRMED/,
  );
  await expect(dialog.getByRole("link", { name: /^共用のカテゴリ12/ })).toHaveAttribute(
    "href",
    /fromMonth=2026-12.*categoryFilter=sample-13.*spendingScope=CONFIRMED/,
  );
  await page.keyboard.press("Escape");
  await selectPrevious.click();
  await expect(page.getByText("この月の支出はありません")).toBeVisible();
  await expect(page.getByRole("button", { name: "すべてのカテゴリ" })).toHaveCount(0);
  expect(await chartPositions()).toEqual(initialPositions);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    width,
  );
});
