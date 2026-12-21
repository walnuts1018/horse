import { expect, test } from "@playwright/test";

test("日本語の変換中は検索せず、確定した語で絞り込む", async ({ page }) => {
  await page.clock.install();
  await page.goto("/iframe.html?id=pages-ledger-filters--ime-search&viewMode=story");
  const input = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const applied = page.getByRole("status", { name: "適用した検索語" });

  await input.dispatchEvent("compositionstart");
  await input.fill("ぎゅうにゅう");
  await page.clock.runFor(400);
  await expect(applied).toBeEmpty();
  await expect(input).toHaveAccessibleDescription("検索前の一覧を表示中");

  await input.fill("牛乳");
  await input.dispatchEvent("compositionend", { data: "牛乳" });
  await page.clock.runFor(400);
  await expect(applied).toHaveText("牛乳");
  await expect(input).toHaveValue("牛乳");
  await expect(page.getByRole("group", { name: "適用中の条件" })).toHaveCount(0);
  await expect(input).toBeFocused();
});
