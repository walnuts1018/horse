import { expect, test } from "@playwright/test";

test("設定の履歴を開き、削除画面で添付の保存導線を確認できる", async ({ page }) => {
  const story = encodeURIComponent("画面-設定--allocation");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const tabs = page.getByRole("tablist", { name: "設定項目" });
  await expect(tabs.getByRole("tab")).toHaveText([
    "メンバー",
    "負担",
    "決済手段",
    "カテゴリ",
    "店舗",
    "データ",
  ]);
  await page.getByText("負担割合の履歴", { exact: true }).click();
  await expect(page.getByText("2026-12-15", { exact: true })).toBeVisible();
  await expect(page.getByText("2026-11-20", { exact: true })).toBeVisible();
  await expect(page.getByRole("tab", { name: "予算・予定" })).toHaveCount(0);
  await tabs.getByRole("tab", { name: "データ", exact: true }).click();
  await page.getByRole("button", { name: "家計簿を削除", exact: true }).click();
  const confirm = page.getByRole("alertdialog", { name: "家計簿を削除しますか？" });
  await expect(confirm.getByRole("link", { name: "CSVを書き出す" })).toHaveAttribute(
    "download",
    "",
  );
  await expect(confirm.getByRole("link", { name: "添付ファイルを開く" })).toHaveAttribute(
    "href",
    /\/review\?tab=documents$/,
  );
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
});
