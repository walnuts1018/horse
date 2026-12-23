import { expect, test } from "@playwright/test";

test("日本時間の月初に発生した入金を当月の履歴に表示する", async ({ page }) => {
  await page.goto("/iframe.html?id=pages-analysis-ledger--recent-activity&viewMode=story");
  const funding = page.getByRole("listitem").filter({ hasText: "共用プールへの入金" });
  await expect(funding.locator("time")).toHaveText("2026-06-01");
});

test("日付だけの明細を月の取引に表示し、金額不明と0円を区別する", async ({ page }) => {
  const story = encodeURIComponent("画面-支出内訳--with-activity");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const dated = page.getByRole("listitem").filter({ hasText: "書店" });
  await expect(dated.locator("time")).toHaveAttribute("datetime", /^\d{4}-\d{2}-10$/);
  await expect(dated).toContainText("￥0");
  const undated = page.getByRole("listitem").filter({ hasText: "店舗不明" });
  await expect(undated).toContainText("金額不明");
  await expect(undated).not.toContainText("￥0");
});

test("品目の単価取得に失敗しても、支出内訳を残して単価だけを再取得できる", async ({ page }) => {
  const story = encodeURIComponent("画面-支出内訳--price-retry");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  await page.getByRole("combobox", { name: "集計", exact: true }).selectOption("item", {
    timeout: 10_000,
  });

  const price = page.getByRole("region", { name: "品目別の価格" });
  await expect(price.getByRole("columnheader", { name: "平均購入額" })).toBeVisible();
  await expect(price.getByRole("row", { name: /牛乳/ })).toContainText("270");

  const metric = price.getByRole("combobox", { name: "比較する価格" });
  await metric.selectOption("effective");
  await expect(price.getByRole("alert")).toHaveText("単価を取得できませんでした。");
  await expect(page.getByRole("heading", { name: "支出内訳" })).toBeVisible();
  await expect(metric).toHaveValue("effective");

  await price.getByRole("button", { name: "単価を再取得" }).click();
  await expect(price.getByRole("columnheader", { name: "初回" })).toBeVisible();
  await expect(price.getByRole("columnheader", { name: "最新" })).toBeVisible();
  await expect(price.getByRole("row", { name: /牛乳/ })).toContainText("270");
  await metric.selectOption("printed");
  await expect(price.getByRole("row", { name: /牛乳/ })).toContainText("印字単価");
  const widths = await page.evaluate(() => ({
    content: document.documentElement.scrollWidth,
    viewport: document.documentElement.clientWidth,
  }));
  expect(widths.content).toBeLessThanOrEqual(widths.viewport);
});
