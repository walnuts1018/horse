import { expect, test } from "@playwright/test";

test("品目は未送信の変更だけを破棄でき、送信中の変更や競合は編集画面で扱う", async ({ page }) => {
  await page.clock.install();
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-帳簿--legacy-item-editing") + "&viewMode=story",
  );
  const row = page.locator(".ledger-item-row").filter({ hasText: "食器用洗剤" });
  const edit = row.getByRole("button", { name: "食器用洗剤を編集" });
  const editor = page.getByRole("dialog", { name: "食器用洗剤を編集" });
  const confirmation = page.getByRole("alertdialog", { name: "未保存の変更を破棄しますか？" });
  await edit.click();
  await editor.getByRole("textbox", { name: "品名", exact: true }).fill("台所用洗剤");
  await page.keyboard.press("Escape");
  await expect(confirmation).toBeVisible();
  await page.clock.fastForward(1_000);
  await expect(page.locator("body")).not.toHaveAttribute("data-legacy-item-sends");
  await confirmation.getByRole("button", { name: "キャンセル" }).click();
  await expect(editor.getByRole("textbox", { name: "品名", exact: true })).toHaveValue(
    "台所用洗剤",
  );
  await page.clock.fastForward(1_000);
  await expect(page.locator("body")).toHaveAttribute("data-legacy-item-sends", "1");
  await expect(editor.getByRole("button", { name: "閉じる", exact: true })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(confirmation).toHaveCount(0);
  await page.evaluate(() => window.dispatchEvent(new Event("horse:legacy-edit-response")));
  await expect(editor.getByRole("button", { name: "自分の変更を再適用" })).toBeVisible();
  await editor.getByRole("button", { name: "最新の記録を使う" }).click();
  await expect(editor).toBeHidden();
  await expect(edit).toBeFocused();
});
