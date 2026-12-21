import { expect, test } from "@playwright/test";

test("会計を開閉しても合計と操作位置が動かず、負担の名前・率・金額がまとまる", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const id = encodeURIComponent("画面-帳簿--adjusted-purchases");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const toggle = page.getByRole("button", { name: /^合成カフェ/ });
  await expect(toggle).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const headingParts = () =>
    toggle.evaluate((header) =>
      [".purchase-overview-summary", ".purchase-overview-value", ":scope > svg"].map((selector) => {
        const part = header.querySelector(selector);
        if (!part) throw new Error(`Missing header part: ${selector}`);
        const { x, y, width, height } = part.getBoundingClientRect();
        return [x + window.scrollX, y + window.scrollY, width, height];
      }),
    );
  const collapsed = await headingParts();
  await toggle.press("Enter");
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  expect(await headingParts()).toEqual(collapsed);

  const pencil = page.getByRole("button", { name: "会計を訂正" });
  await expect(pencil).toBeVisible();
  expect(await pencil.boundingBox()).toMatchObject({ width: 44, height: 44 });
  await page.keyboard.press("Tab");
  await expect(pencil).toBeFocused();

  const shares = page.locator(".expanded-item .ledger-item-burden-share");
  await expect(shares).toHaveText([/花子 33\.3%（[¥￥]372）/, /太郎 66\.7%（[¥￥]744）/]);
  const first = shares.first();
  const [name, values] = await Promise.all([
    first.locator(".ledger-item-burden-name").boundingBox(),
    first.locator(".ledger-item-burden-values").boundingBox(),
  ]);
  expect(name?.y).toBe(values?.y);

  await toggle.press("Enter");
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(pencil).toHaveCount(0);
  expect(await headingParts()).toEqual(collapsed);

  await page.getByRole("button", { name: "品目", exact: true }).click();
  const itemButton = page
    .locator(".ledger-item-row")
    .filter({ hasText: "合成カフェ" })
    .getByRole("button", { name: "牛乳の会計を開く" });
  await expect(itemButton).toBeVisible();
  const [item, amount, chevron] = await Promise.all([
    itemButton.locator("strong").boundingBox(),
    itemButton.locator(".ledger-item-amount").boundingBox(),
    itemButton.locator("svg").boundingBox(),
  ]);
  expect(Math.abs(item!.y - amount!.y)).toBeLessThanOrEqual(3);
  expect(amount!.x).toBeLessThan(chevron!.x);
  await itemButton.press("Enter");
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await page.getByRole("button", { name: "品目一覧に戻る" }).press("Enter");
  await expect(itemButton).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
});
