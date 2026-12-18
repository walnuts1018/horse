import { expect, test } from "@playwright/test";

test("共有下書きの保存通知が先に届いても追加入力を競合にせず保存する", async ({ page }) => {
  const story = encodeURIComponent("画面-共有下書き--own-save-notification");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const merchant = page.getByRole("combobox", { name: "店名" });
  await expect(merchant).toHaveValue("青果店 西口");
  await expect(page.getByText("同期中", { exact: true })).toBeVisible();
  await merchant.fill("青果店 東口");

  await page.evaluate(() => window.dispatchEvent(new Event("story:draft-notification")));

  await expect
    .poll(() =>
      page.evaluate(() =>
        localStorage.getItem(
          "horse:shared-purchase-draft-recovery:v1:settings-story-draft-notification",
        ),
      ),
    )
    .toBeNull();
  await expect(merchant).toHaveValue("青果店 東口");
  await expect(page.getByRole("heading", { name: "別の編集があります" })).toBeHidden();
});
