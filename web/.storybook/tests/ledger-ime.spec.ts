import { expect, test } from "@playwright/test";

test("日本語の変換中は検索せず、確定した語で絞り込む", async ({ page }) => {
  await page.clock.install();
  await page.goto("/iframe.html?id=pages-ledger-filters--purchases&viewMode=story");
  const input = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const applied = page.getByRole("group", { name: "適用中の条件" });

  await input.dispatchEvent("compositionstart");
  await input.fill("ぎゅうにゅう");
  await page.clock.runFor(400);
  await expect(applied).toHaveCount(0);

  await input.fill("牛乳");
  await input.dispatchEvent("compositionend", { data: "牛乳" });
  await page.clock.runFor(400);
  await expect(applied.getByRole("button", { name: /牛乳.*解除/ })).toBeVisible();
  await expect(input).toBeFocused();
});
