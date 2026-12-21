import { expect, test } from "@playwright/test";

const settings = "/iframe.html?id=" + encodeURIComponent("画面-設定--catalog") + "&viewMode=story";

test("カテゴリを別画面で追加し、会計が参照していないものだけ削除できる", async ({ page }) => {
  await page.goto(settings);
  const add = page.getByRole("button", { name: "カテゴリを追加" });
  await add.click();
  const create = page.getByRole("dialog", { name: "カテゴリを追加" });
  const name = create.getByRole("textbox", { name: "カテゴリ名" });
  await expect(name).toBeFocused();
  await expect(create.getByRole("combobox")).toHaveCount(0);
  const bounds = await create.boundingBox();
  expect(bounds).not.toBeNull();
  if (page.viewportSize()!.width <= 760) {
    await expect
      .poll(async () => {
        const box = (await create.boundingBox())!;
        return Math.round(box.y + box.height);
      })
      .toBe(page.viewportSize()!.height);
  } else {
    const box = bounds!;
    expect(Math.abs(box.x + box.width / 2 - page.viewportSize()!.width / 2)).toBeLessThan(2);
  }
  await name.fill("書籍");
  await create.getByRole("button", { name: "追加", exact: true }).click();
  await expect(create).toBeHidden();

  const openDelete = async (category: string) => {
    await page.getByRole("button", { name: category + "の操作", exact: true }).click();
    await page.getByRole("menuitem", { name: "カテゴリを削除" }).click();
    return page.getByRole("dialog", { name: "カテゴリを削除" });
  };
  const removeAdded = await openDelete("書籍");
  await expect(removeAdded.getByRole("button", { name: "キャンセル" })).toBeFocused();
  await removeAdded.getByRole("button", { name: "削除", exact: true }).click();
  await expect(page.getByRole("button", { name: "書籍の操作" })).toHaveCount(0);

  const removeUsed = await openDelete("食費");
  await removeUsed.getByRole("button", { name: "削除", exact: true }).click();
  await expect(removeUsed.getByRole("alert")).toContainText("会計で使用中");
  await removeUsed.getByRole("button", { name: "キャンセル" }).click();
  await expect(page.getByRole("button", { name: "食費の操作" })).toBeFocused();
});

test("色見本から追加色を選び、保存して再度開いても同じ色を表示する", async ({ page }) => {
  await page.goto(settings);
  const swatch = page.getByRole("button", { name: "食費の色を変更" });
  await swatch.click();
  const editor = page.getByRole("dialog", { name: "カテゴリの色" });
  await expect(editor.getByRole("radio", { name: "緑", exact: true })).toBeChecked();
  const next = editor.getByRole("radio", { name: "桃色" });
  await next.check();
  await editor.getByRole("button", { name: "保存", exact: true }).click();
  await expect(editor).toBeHidden();
  await expect(swatch).toBeFocused();
  await expect(swatch.locator(".category-color-dot")).toHaveCSS(
    "background-color",
    "rgb(191, 118, 160)",
  );

  await swatch.click();
  await expect(next).toBeChecked();
  await expect(editor.getByRole("button", { name: "変更なし" })).toBeDisabled();
});
