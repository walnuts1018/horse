import { expect, test } from "@playwright/test";

for (const clear of [false, true]) {
  test(
    clear ? "購入時刻を消して日付だけで登録する" : "新規購入に秒まで指定する",
    async ({ page }) => {
      const story = encodeURIComponent("画面-買い物を追加--time-entry");
      await page.goto(`/iframe.html?id=${story}&viewMode=story`);
      const item = (await page.getByLabel("品名", { exact: true }).boundingBox())!;
      const duplicates = (await page.getByRole("button", { name: "重複を確認" }).boundingBox())!;
      expect(duplicates.y).toBeGreaterThanOrEqual(item.y + item.height);
      await page.getByRole("button", { name: /^購入日時/ }).click();
      const day = page.getByLabel("日付", { exact: true });
      const time = page.getByLabel("時刻（任意）", { exact: true });
      await expect(time).toHaveValue("");
      await day.fill("2026-12-18");
      await time.fill("01:02:03");
      if (clear) {
        const clearButton = page.getByRole("button", { name: "時刻を消す" });
        expect((await clearButton.boundingBox())?.height).toBeGreaterThanOrEqual(44);
        await clearButton.click();
        await expect(time).toHaveValue("");
        await expect(page.getByRole("group", { name: "時刻（任意）の入力" })).toBeFocused();
      }
      await page.getByLabel("品名", { exact: true }).fill("牛乳");
      await page.getByLabel("金額", { exact: true }).fill("120");
      await page.getByRole("button", { name: "品目を追加", exact: true }).click();
      await page.getByRole("button", { name: "記録する", exact: true }).click();
      await expect(page.getByRole("status", { name: "送信する購入日時" })).toHaveText(
        clear ? "DATE_ONLY 2026-12-17T15:00:00.000Z" : "DATE_TIME 2026-12-17T16:02:03.000Z",
      );
    },
  );
}

test("未登録の時刻編集では時刻入力を自動的に開かない", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--detailed");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  await page.getByRole("button", { name: "会計を訂正" }).click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await dialog.getByRole("button", { name: "時刻を編集", exact: true }).click();
  await expect(dialog.getByRole("group", { name: "時刻の入力", exact: true })).toBeFocused();
  await expect(dialog.getByLabel("時刻", { exact: true })).toHaveValue("");
  await page.keyboard.press("Tab");
  await expect(dialog.getByLabel("時刻", { exact: true })).toBeFocused();
});
