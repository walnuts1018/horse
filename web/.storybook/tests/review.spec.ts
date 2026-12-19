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

test("確認画面は購読停止を表示し、タブ復帰で取引を取り直す", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--reconnect") + "&viewMode=story",
  );
  const previous = page.getByRole("heading", { name: "駅前スーパー" });
  await expect(previous).toBeVisible({ timeout: 15_000 });
  await page.evaluate(() => window.dispatchEvent(new Event("horse:review-disconnect")));
  const reconnect = page.getByRole("button", { name: "再接続" });
  await expect(reconnect).toBeVisible();
  await expect(page.getByRole("heading", { name: "復帰後の店" })).toHaveCount(0);
  await page.evaluate(() => {
    window.addEventListener(
      "horse:review-refetch",
      () => {
        document.body.dataset.reviewRefetch = "started";
      },
      { once: true },
    );
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.locator("body")).toHaveAttribute("data-review-refetch", "started");
  await expect(previous).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event("horse:review-release")));
  await expect(page.getByRole("heading", { name: "復帰後の店" })).toBeVisible();
  await expect(reconnect).toHaveCount(0);
});

test("未確認の取引を削除し、削除済みから戻す", async ({ page }) => {
  await page.goto("/iframe.html?id=" + encodeURIComponent("画面-確認--mobile") + "&viewMode=story");
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
  await page.getByRole("button", { name: "削除", exact: true }).click();
  await page
    .getByRole("alertdialog", { name: "この取引を削除しますか？" })
    .getByRole("button", { name: "削除する" })
    .click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeFocused();
  await page.getByText("削除済み (1件)", { exact: true }).click();
  await page.getByRole("button", { name: "未確認に戻す" }).click();
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
});

test("保存済みの削除は画面を開き直しても戻せる", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--with-deleted") + "&viewMode=story",
  );
  await page.reload();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeVisible();
  await page.getByText("削除済み (1件)", { exact: true }).click();
  await page.getByRole("button", { name: "未確認に戻す" }).click();
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
});
