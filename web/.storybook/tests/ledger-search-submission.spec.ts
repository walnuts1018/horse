import { expect, test } from "@playwright/test";

test("前の検索語が反映される前に元の語へ戻しても最後の入力を適用する", async ({ page }) => {
  await page.clock.install();
  await page.goto("/iframe.html?id=pages-ledger-filters--delayed-search&viewMode=story");
  const input = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const submitted = page.getByRole("status", { name: "適用した検索語" });
  await expect(submitted).toHaveText("米");

  await input.fill("パン");
  await input.press("Enter");
  await input.fill("米");
  await page.clock.runFor(180);
  await expect(submitted).toHaveText("パン");
  await expect(input).toHaveAccessibleDescription("「パン」の検索結果を表示中");
  await expect(input).toHaveValue("米");
  await page.clock.runFor(400);
  await expect(submitted).toHaveText("米");
  await expect(input).toBeFocused();
});

test("取り消した検索と同じ語をEnterで再試行できる", async ({ page }) => {
  await page.goto("/iframe.html?id=pages-ledger-filters--cancelled-search&viewMode=story");
  const input = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const submitted = page.getByRole("status", { name: "適用した検索語" });
  await expect(submitted).toHaveText("米");

  await input.fill("パン");
  await input.press("Enter");
  await expect(submitted).toHaveText("米");
  await expect(input).toHaveAccessibleDescription("「米」の検索結果を表示中");
  await expect(input).toHaveValue("パン");
  await input.press("Enter");
  await expect(submitted).toHaveText("パン");
  await page.getByRole("button", { name: "検索をクリア" }).click();
  await expect(submitted).toBeEmpty();
  await expect(input).toBeEmpty();
  await expect(input).toBeFocused();
});

test("店舗別の条件で0件になっても一覧からすべての条件を解除できる", async ({ page }) => {
  await page.goto("/iframe.html?id=画面-帳簿--empty-merchant-search&viewMode=story");
  await expect(page.getByText("条件に一致する会計はありません")).toBeVisible();
  const filters = page.getByRole("group", { name: "適用中の条件" });
  await expect(filters.getByRole("button", { name: "店舗: 閉店した店舗を解除" })).toBeVisible();
  await expect(filters.getByRole("button", { name: "確定のみを解除" })).toBeVisible();

  await page.getByRole("button", { name: "絞り込みを解除", exact: true }).press("Enter");
  await expect(page.getByText("駅前スーパー", { exact: true })).toBeVisible();
  await expect(filters).not.toBeVisible();
  const filterButton = page.getByRole("button", { name: "絞り込み", exact: true });
  await expect(filterButton).toBeFocused();
  await filterButton.click();
  await expect(page.getByRole("combobox", { name: "会計額の基準", exact: true })).toHaveValue("");
});

test("月を一つの条件として解除し、残りの条件へキーボードフォーカスを渡す", async ({ page }) => {
  await page.goto("/iframe.html?id=pages-ledger-filters--purchases&viewMode=story");
  const trigger = page.getByRole("button", { name: "絞り込み", exact: true });
  await trigger.click();
  const filter = page.getByRole("dialog", { name: "絞り込み" });
  await filter.getByRole("button", { name: "今月" }).click();
  await filter.getByRole("combobox", { name: "カテゴリ" }).selectOption("category-food");
  await filter.getByLabel("下限", { exact: true }).fill("￥１，２８０");
  await filter.getByRole("button", { name: "適用" }).click();
  await expect(trigger).toHaveAccessibleDescription("3件の絞り込みを適用中");
  const period = page.getByRole("button", { name: /^期間:/ });
  const category = page.getByRole("button", { name: /^カテゴリ:/ });
  const minimum = page.getByRole("button", { name: "会計額: ￥1,280以上を解除" });
  await expect(period).toHaveCount(1);
  await period.press("Enter");
  await expect(category).toBeFocused();
  await expect(page.getByRole("dialog", { includeHidden: true })).toHaveCount(0);
  await expect(category).toBeFocused();
  await category.press("Enter");
  await expect(minimum).toBeFocused();
  await minimum.press("Enter");
  await expect(trigger).toBeFocused();
});

function layoutBox(element: HTMLElement | SVGElement) {
  if (!(element instanceof HTMLElement)) throw new TypeError("Expected an HTML element");
  return { left: element.offsetLeft, width: element.offsetWidth };
}

test("狭い画面で期間を選び直しても適用ボタンと検索欄が動かない", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 700 });
  await page.goto("/iframe.html?id=pages-ledger-filters--purchases&viewMode=story");
  const trigger = page.getByRole("button", { name: "絞り込み", exact: true });
  const search = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const initialSearchWidth = (await search.evaluate(layoutBox)).width;
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "絞り込み" });
  const apply = dialog.getByRole("button", { name: "適用" });
  const initialApplyBox = await apply.evaluate(layoutBox);
  const month = dialog.getByRole("button", { name: "今月", exact: true });
  await month.click();
  await expect(month).toHaveAttribute("aria-pressed", "true");
  await expect(dialog.getByRole("button", { name: "条件をリセット" })).toBeVisible();
  expect(await apply.evaluate(layoutBox)).toEqual(initialApplyBox);
  await month.click();
  await expect(month).toHaveAttribute("aria-pressed", "false");
  await expect(dialog.getByRole("button", { name: "条件をリセット" })).toBeHidden();
  await month.click();
  await apply.click();
  await expect(page.getByRole("button", { name: /^期間: .*を解除$/ })).toBeVisible();
  expect((await search.evaluate(layoutBox)).width).toBe(initialSearchWidth);
});

test("絞り込み条件を解除しても検索語は残り、Escapeで検索語だけを消せる", async ({ page }) => {
  await page.goto("/iframe.html?id=pages-ledger-filters--filtered-purchases&viewMode=story");
  const search = page.getByRole("searchbox", { name: "店名・品名で検索" });
  await expect(search).toHaveValue("牛乳");
  await page.getByRole("button", { name: "条件をすべて解除" }).click();
  await expect(search).toHaveValue("牛乳");
  await expect(page.getByRole("group", { name: "適用中の条件" })).toHaveCount(0);
  await search.press("Escape");
  await expect(search).toBeEmpty();
  await expect(search).toBeFocused();
});
