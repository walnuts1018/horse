import { expect, test } from "@playwright/test";

const story =
  "/iframe.html?id=" + encodeURIComponent("画面-確認--link-statement-line") + "&viewMode=story";

test("長い候補でも一覧の幅を変えず、紐付けの失敗後も選択を保つ", async ({ page }) => {
  await page.goto(story);
  const list = page.getByRole("region", { name: "明細一覧", includeHidden: true });
  const open = page.getByRole("button", { name: "照合・紐付け" });
  await expect(open).toBeVisible();
  await expect(list).not.toContainText("mcp:");
  await expect(list.locator("time")).toHaveText("2026-12-12");
  await expect(list).toContainText("￥0");
  const size = () =>
    list.evaluate((element) => ({
      width: element.getBoundingClientRect().width,
      document: document.documentElement.scrollWidth,
      viewport: document.documentElement.clientWidth,
    }));
  const before = await size();
  await open.click();
  const editor = page.getByRole("dialog", { name: "明細を紐付け" });
  await expect(editor).toBeVisible();
  await expect(editor.locator("time")).toHaveText("2026-12-12");
  await expect(editor).toContainText("￥0");
  const select = editor.getByRole("combobox", { name: "紐付け先の会計" });
  await expect(select.locator('option[value="story-purchase-b"]')).toHaveCount(1);
  expect(await size()).toEqual(before);
  expect(before.document).toBe(before.viewport);
  await expect
    .poll(() =>
      editor.evaluate((element) => {
        const bounds = element.getBoundingClientRect();
        return {
          fits: bounds.left >= 0 && bounds.right <= innerWidth + 1,
          positioned:
            innerWidth <= 760
              ? Math.abs(bounds.bottom - innerHeight) <= 1
              : Math.abs((bounds.left + bounds.right) / 2 - innerWidth / 2) <= 1,
          noOverflow: element.scrollWidth <= element.clientWidth + 1,
        };
      }),
    )
    .toEqual({ fits: true, positioned: true, noOverflow: true });

  const submit = editor.getByRole("button", { name: "紐付ける" });
  await expect(submit).toHaveAccessibleDescription("紐付け先を選んでください。");
  await submit.press("Enter");
  await expect(editor.getByText("紐付け先を選んでください。")).toBeVisible();

  const search = editor.getByRole("searchbox", { name: "会計を検索" });
  await search.fill("牛乳");
  await search.dispatchEvent("compositionstart");
  await search.press("Enter");
  await expect(select.locator('option[value="story-purchase-a"]')).toHaveCount(1);
  await expect(search).toBeFocused();
  await search.dispatchEvent("compositionend");
  await search.press("Enter");
  await expect(select.locator('option[value="story-purchase-a"]')).toHaveCount(0);
  await expect(search).toBeFocused();
  await select.selectOption("story-purchase-b");

  await editor.getByRole("button", { name: "閉じる" }).click();
  const discard = page.getByRole("alertdialog", { name: "編集中の紐付けを破棄しますか？" });
  await discard.getByRole("button", { name: "編集を続ける" }).click();
  await expect(discard).toBeHidden();
  await expect(select).toHaveValue("story-purchase-b");

  await submit.click();
  await expect(editor.getByRole("alert")).toContainText("紐付けできませんでした");
  await expect(select).toHaveValue("story-purchase-b");
  await editor.getByRole("button", { name: "閉じる" }).click();
  await discard.getByRole("button", { name: "破棄する", exact: true }).click();
  await expect(editor).toBeHidden();
  await expect(open).toBeFocused();
  expect(await size()).toEqual(before);

  await open.click();
  await select.selectOption("story-purchase-b");
  await submit.click();
  await expect(editor).toBeHidden();
  await expect(list.getByText("明細を紐付けました。")).toBeVisible();
  await expect(list.getByText("未照合の明細はありません")).toBeVisible();
});
