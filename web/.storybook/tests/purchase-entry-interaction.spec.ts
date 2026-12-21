import { expect, test } from "@playwright/test";

test("金額を読み取って符号を変え、品目を削除した後も編集を続けられる", async ({ page }) => {
  await page.route("**/purchases/category-colors/story-purchase-create", (route) =>
    route.fulfill({
      json: {
        colors: [{ category_id: "story-food", chart_color: null, chart_color_index: 12 }],
      },
    }),
  );
  const id = encodeURIComponent("画面-買い物を追加--entry");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const name = page.getByPlaceholder("品名", { exact: true });
  const amount = page.getByPlaceholder("金額(円)", { exact: true });
  const toggleSign = page.getByRole("button", { name: "金額の正負を切り替える", exact: true });
  const category = page.getByRole("combobox", { name: "新しい品目のカテゴリ" });
  await category.selectOption({ label: "食費" });
  const foodColor = "rgb(191, 118, 160)";
  await expect(category.locator("..").locator(".category-color-dot")).toHaveCSS(
    "background-color",
    foodColor,
  );
  await name.fill("合成品目");
  await amount.fill("123456789012");
  const target = await toggleSign.boundingBox();
  expect(target?.width).toBeGreaterThanOrEqual(44);
  expect(target?.height).toBeGreaterThanOrEqual(44);
  await toggleSign.click();
  await expect(amount).toBeFocused();
  await expect(amount).toHaveValue("-123456789012");
  expect(
    await amount.evaluate((input) => {
      if (!(input instanceof HTMLInputElement)) return false;
      const { width, paddingLeft, paddingRight, font } = getComputedStyle(input);
      const context = document.createElement("canvas").getContext("2d");
      if (!context) return false;
      context.font = font;
      return (
        context.measureText(input.value).width <=
        Number.parseFloat(width) - Number.parseFloat(paddingLeft) - Number.parseFloat(paddingRight)
      );
    }),
  ).toBe(true);

  await amount.press("Enter");
  const rowCategory = page.getByRole("combobox", { name: "カテゴリ", exact: true });
  await expect(rowCategory).toHaveValue("story-food");
  await expect(rowCategory.locator("..").locator(".category-color-dot")).toHaveCSS(
    "background-color",
    foodColor,
  );
  await name.fill("続きの品目");
  await amount.fill("100");
  await amount.press("Enter");
  const remove = page.getByRole("button", { name: "合成品目を削除", exact: true });
  await remove.press("Enter");
  await expect(remove).toHaveCount(0);
  await expect(page.getByRole("button", { name: "続きの品目を削除", exact: true })).toBeFocused();
});
