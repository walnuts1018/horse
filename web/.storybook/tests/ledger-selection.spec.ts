import { expect, test } from "@playwright/test";

test("帳簿は通常表示で選択欄を隠し、会計と品目の選択を切り分ける", async ({ page }) => {
  await page.goto("/iframe.html?id=" + encodeURIComponent("画面-帳簿--mobile") + "&viewMode=story");
  const purchase = page.getByRole("checkbox", { name: /^駅前スーパー.*を選択$/ });
  const milk = page.getByRole("checkbox", { name: /^牛乳.*を選択$/ });
  await page.getByRole("button", { name: /駅前スーパー/ }).tap();
  await expect(purchase).toHaveCount(0);
  await expect(milk).toHaveCount(0);

  await page.getByRole("button", { name: "品目をまとめて選択" }).tap();
  await milk.tap();
  await expect(milk).toBeChecked();
  await expect(page.getByText("1品目を選択中")).toBeVisible();
  await expect(purchase).toHaveCount(0);
  await expect(page.getByRole("button", { name: "まとめて選択", exact: true })).toHaveCount(0);

  await page.getByRole("button", { name: "品目", exact: true }).tap();
  await expect(milk).toHaveCount(0);
  const start = page.getByRole("button", { name: "まとめて選択", exact: true });
  await start.focus();
  await start.press("Enter");
  await expect(milk).not.toBeChecked();
  await milk.focus();
  await milk.press("Space");
  await expect(milk).toBeChecked();
  await page.getByRole("button", { name: "選択解除" }).tap();
  await expect(milk).not.toBeChecked();

  const finish = page.getByRole("button", { name: "選択を終了" });
  await finish.focus();
  await finish.press("Enter");
  await expect(milk).toHaveCount(0);
  await expect(start).toBeFocused();
  const viewport = page.viewportSize();
  if (!viewport) throw new Error("画面サイズを取得できません");
  expect(await page.locator("html").evaluate((el) => el.scrollWidth)).toBeLessThanOrEqual(
    viewport.width,
  );
});
