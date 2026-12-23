import { expect, test } from "@playwright/test";

test("長い名前の支払い元を選んでも買い物の入力欄がはみ出さない", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-買い物を追加--long-payer-name") +
      "&viewMode=story",
  );

  const payer = page.getByRole("combobox", { name: "支払い元", exact: true });
  const longPayerId = "member:story-hanako";
  await expect(payer.locator(`option[value="${longPayerId}"]`)).toHaveText(
    "HouseholdMember".repeat(8),
  );

  const measure = () =>
    payer.evaluate((select) => {
      const root = document.documentElement;
      const field = select.getBoundingClientRect();
      const label = select.closest("label")!.getBoundingClientRect();
      return {
        viewport: root.clientWidth,
        page: root.scrollWidth,
        field: field.width,
        label: label.width,
      };
    });
  const before = await measure();
  expect(before.page).toBe(before.viewport);
  expect(before.field).toBeLessThanOrEqual(before.label);

  await payer.selectOption(longPayerId);
  await expect(payer).toHaveValue(longPayerId);
  expect(await measure()).toEqual(before);

  const item = page.getByLabel("品名", { exact: true });
  await item.fill("パン");
  await expect(item).toHaveValue("パン");
});

test("スマホを横向きにしても編集シートを利用できる", async ({ page, hasTouch }) => {
  test.skip(!hasTouch, "タッチ端末の横向きレイアウトを検証する");
  await page.setViewportSize({ width: 844, height: 390 });
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-設定--catalog") + "&viewMode=story",
  );

  const open = page.getByRole("button", { name: "カテゴリを追加" });
  await open.click();
  const dialog = page.getByRole("dialog", { name: "カテゴリを追加" });
  await expect(dialog.locator(':scope > [aria-hidden="true"]')).toBeVisible();
  const input = dialog.getByRole("textbox", { name: "カテゴリ名" });
  await expect(input).toBeFocused();
  await expect(input).toHaveCSS("font-size", "16px");
  await expect
    .poll(() =>
      dialog.evaluate((popup) => {
        const bounds = popup.getBoundingClientRect();
        return {
          bottom: Math.round(bounds.bottom),
          scrollsHorizontally: popup.scrollWidth > popup.clientWidth,
        };
      }),
    )
    .toEqual({ bottom: 390, scrollsHorizontally: false });
  await expect(dialog.getByRole("button", { name: "キャンセル" })).toBeInViewport();

  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(open).toBeFocused();
});
