import { expect, test } from "@playwright/test";

test("金額順に確定し、次の取引へ進んだあと元に戻せる", async ({ page }) => {
  await page.goto("/iframe.html?id=" + encodeURIComponent("画面-確認--mobile") + "&viewMode=story");
  const first = page.getByRole("heading", { name: "中央市場" });
  await expect(first).toBeVisible();
  expect(await page.locator("html").evaluate((el) => el.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
  await page.getByRole("button", { name: "確定", exact: true }).click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeFocused();
  await page.getByText("確認を取り消す (1件)").click();
  await page.getByRole("button", { name: "未確認に戻す" }).click();
  await expect(first).toBeVisible();
});

test("一括確定の前に件数・合計・未精算額を表示する", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--estimate") + "&viewMode=story",
  );
  await page.getByRole("button", { name: "一括確定" }).click();
  const modal = page.getByRole("alertdialog", { name: "2件を確定" });
  await expect(modal.getByText(/合計 .*4,080/)).toBeVisible();
  await expect(modal.getByText(/.0 → .2,040/)).toBeVisible();
  await expect(modal.getByRole("button", { name: "戻る" })).toBeFocused();
  await modal.getByRole("button", { name: "戻る" }).click();
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
});
