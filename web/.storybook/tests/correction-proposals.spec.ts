import { expect, test } from "@playwright/test";

test("競合中は適用せず、選び直した訂正の金額と精算への影響を確認して適用する", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-訂正提案--corrections") + "&viewMode=story",
  );
  await page.getByRole("button", { name: "読み込み済みを選択" }).click();
  await page.getByRole("button", { name: "変更内容を確認" }).click();
  const conflict = page.getByRole("alertdialog", { name: "選んだ提案を適用できません" });
  await expect(conflict.getByText("変更が重なる提案です。", { exact: false })).toHaveCount(2);
  await expect(conflict.getByRole("button", { name: "適用する" })).toBeDisabled();
  await conflict.getByRole("button", { name: "戻る" }).click();
  await expect(page.getByRole("button", { name: "変更内容を確認" })).toBeFocused();

  await page
    .getByRole("checkbox", { name: /駅前の店/ })
    .nth(1)
    .uncheck();
  await page.getByRole("button", { name: "変更内容を確認" }).click();
  const preview = page.getByRole("alertdialog", { name: "1件の訂正を適用" });
  await expect(preview.getByText(/会計合計.*200.*200/)).toBeVisible();
  await expect(preview.getByText("未精算額は変わりません。")).toBeVisible();
  await preview.getByText("会計ごとの変更", { exact: true }).click();
  await expect(preview.getByText(/→ .*10:05/)).toBeVisible();
  await expect(preview.getByRole("button", { name: "適用する" })).toBeEnabled();
  expect(await page.locator("html").evaluate((element) => element.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
  await preview.getByRole("button", { name: "適用する" }).click();
  await expect(page.getByText("1件の訂正を適用しました。")).toBeVisible();
  await expect(page.getByText("適用済み", { exact: false })).toBeVisible();
});
