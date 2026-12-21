import { expect, test } from "@playwright/test";

test("競合中は適用せず、選び直した訂正の金額と精算への影響を確認して適用する", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-訂正提案--corrections") + "&viewMode=story",
  );
  const replaced = page.getByRole("listitem").filter({ hasText: "新しい提案に差し替え済み" });
  await expect(replaced.getByRole("checkbox")).toHaveCount(0);
  await replaced.getByRole("button", { name: "駅の売店の訂正提案を取り下げる" }).click();
  const withdrawal = page.getByRole("alertdialog", { name: "訂正提案を取り下げる" });
  await withdrawal.getByRole("button", { name: "取り下げる" }).click();
  await expect(replaced).toHaveCount(0);
  await expect(page.getByRole("checkbox", { name: /駅前の店/ })).toHaveCount(2);
  const versions = page.getByText("提案の内訳", { exact: true });
  await versions.first().click();
  const proposed = page.getByRole("heading", { name: "提案", exact: true }).locator("..");
  await expect(proposed.getByText(/10:05/)).toBeVisible();
  await expect(proposed.locator("strong")).toHaveCount(0);
  await versions.first().click();
  await versions.nth(1).click();
  await expect(proposed.getByText("低脂肪乳")).toBeVisible();
  await expect(proposed.locator("strong")).toHaveText("￥0");
  await versions.nth(1).click();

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
  await expect(preview.getByText(/品目:.*→.*0件/)).toHaveCount(0);
  await expect(preview.getByRole("button", { name: "適用する" })).toBeEnabled();
  expect(await page.locator("html").evaluate((element) => element.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
  await preview.getByRole("button", { name: "適用する" }).click();
  await expect(page.getByText("1件の訂正を適用しました。")).toBeVisible();
  await expect(page.getByText("適用済み", { exact: false })).toBeVisible();
  await expect(page.getByRole("heading", { name: "訂正提案" })).toBeFocused();

  const stale = page.getByRole("listitem").filter({ hasText: "会計が更新済み" });
  const withdraw = stale.getByRole("button", { name: "駅前の店の訂正提案を取り下げる" });
  const confirmation = page.getByRole("alertdialog", { name: "訂正提案を取り下げる" });
  await withdraw.click();
  await expect(confirmation.getByText("駅前の店")).toBeVisible();
  await confirmation.getByRole("button", { name: "戻る" }).click();
  await expect(stale).toBeVisible();
  await withdraw.click();
  await confirmation.getByRole("button", { name: "取り下げる" }).click();
  await expect(page.getByText("訂正提案を取り下げました。")).toBeVisible();
  await expect(stale).toHaveCount(0);
  await expect(page.getByText("適用済み", { exact: false })).toBeVisible();
});

test("会計合計と未精算額が変わらなくても支払元と負担の変更を確認できる", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-訂正提案--offsetting-adjustments") +
      "&viewMode=story",
  );
  await page.getByRole("button", { name: "読み込み済みを選択" }).click();
  await page.getByRole("button", { name: "変更内容を確認" }).click();
  const preview = page.getByRole("alertdialog", { name: "2件の訂正を適用" });
  await expect(preview.getByText(/会計合計.*400.*400/)).toBeVisible();
  await expect(preview.getByText("未精算額は変わりません。")).toBeVisible();

  const market = preview.getByRole("listitem").filter({ hasText: "青果店" });
  await expect(market.getByText("支払元: 花子 → 太郎", { exact: true })).toBeVisible();
  await expect(market.getByText(/花子の負担: .*150 → .*50/)).toBeVisible();
  await expect(market.getByText(/太郎の負担: .*50 → .*150/)).toBeVisible();

  const bakery = preview.getByRole("listitem").filter({ hasText: "パン店" });
  await expect(bakery.getByText("支払元: 太郎 → 花子", { exact: true })).toBeVisible();
  await expect(bakery.getByText(/花子の負担: .*50 → .*150/)).toBeVisible();
  await expect(bakery.getByText(/太郎の負担: .*150 → .*50/)).toBeVisible();
  await preview.getByRole("button", { name: "適用する" }).click();
  await expect(page.getByText("2件の訂正を適用しました。")).toBeVisible();
});

test("取消履歴のある会計で品名・カテゴリの差分と実効合計を確認して承認する", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-訂正提案--item-metadata-after-cancellation") +
      "&viewMode=story",
  );
  await page.getByText("提案の内訳", { exact: true }).click();
  await expect(page.getByText("日用品 → 食費", { exact: true })).toBeVisible();
  await page.getByRole("checkbox", { name: /売店/ }).check();
  const previewButton = page.getByRole("button", { name: "変更内容を確認" });
  await previewButton.click();
  const unavailable = page.getByRole("alertdialog", { name: "選んだ提案を適用できません" });
  await expect(unavailable.getByText(/品目の変更内容を取得できませんでした/).first()).toBeVisible();
  await expect(unavailable.getByRole("button", { name: "適用する" })).toBeDisabled();
  await unavailable.getByRole("button", { name: "戻る" }).click();

  await previewButton.click();
  const preview = page.getByRole("alertdialog", { name: "1件の訂正を適用" });
  await expect(preview.getByText(/会計合計.*900.*900/)).toBeVisible();
  await expect(preview.getByText("未精算額は変わりません。")).toBeVisible();
  const lunch = preview
    .getByRole("listitem")
    .filter({
      has: page.getByText("昼食", { exact: true }),
    })
    .filter({ hasNot: page.getByText("売店", { exact: true }) });
  await expect(lunch.getByText("日用品 → 食費", { exact: true })).toBeVisible();
  const drink = preview
    .getByRole("listitem")
    .filter({
      has: page.getByText("飲み物", { exact: true }),
    })
    .filter({ hasNot: page.getByText("売店", { exact: true }) });
  await expect(drink.getByText("飲み物 → お茶", { exact: true })).toBeVisible();
  await expect(drink.getByText("食費 → 未分類", { exact: true })).toBeVisible();
  await expect(preview.getByText(/割引|￥800/)).toHaveCount(0);
  expect(await page.locator("html").evaluate((element) => element.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
  await preview.getByRole("button", { name: "適用する" }).click();
  await expect(page.getByText("1件の訂正を適用しました。")).toBeVisible();
});
