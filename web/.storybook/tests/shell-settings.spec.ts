import { expect, test } from "@playwright/test";

test("設定の履歴を開き、削除画面で添付の保存導線を確認できる", async ({ page }) => {
  const story = encodeURIComponent("画面-設定--allocation");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const tabs = page.getByRole("tablist", { name: "設定項目" });
  await expect(tabs.getByRole("tab")).toHaveText([
    "メンバー",
    "負担",
    "決済手段",
    "カテゴリ",
    "店舗",
    "書き出し",
    "削除",
  ]);
  await page.getByText("負担割合の履歴", { exact: true }).click();
  await expect(page.locator(`time[datetime="2026-12-15"]`)).toBeVisible();
  await expect(page.locator(`time[datetime="2026-11-20"]`)).toBeVisible();
  await expect(page.getByRole("tab", { name: "予算・予定" })).toHaveCount(0);
  await tabs.getByRole("tab", { name: "書き出し", exact: true }).click();
  const exports = page.getByRole("tabpanel", { name: "書き出し", exact: true });
  await expect(exports.getByRole("link", { name: "CSVを書き出す" })).toBeVisible();
  await expect(exports.getByRole("button", { name: "家計簿を削除" })).toHaveCount(0);

  await tabs.getByRole("tab", { name: "削除", exact: true }).click();
  const deletion = page.getByRole("tabpanel", { name: "削除", exact: true });
  await expect(deletion.getByRole("heading", { name: "家計簿の削除" })).toBeVisible();
  await expect(deletion.getByRole("link", { name: "CSVを書き出す" })).toHaveCount(0);
  const openDelete = deletion.getByRole("button", { name: "家計簿を削除", exact: true });
  await openDelete.click();
  const confirm = page.getByRole("alertdialog", { name: "家計簿を削除しますか？" });
  await expect(confirm.getByRole("link", { name: "CSVを書き出す" })).toHaveAttribute(
    "download",
    "",
  );
  await expect(confirm.getByRole("link", { name: "添付ファイルを確認" })).toHaveAttribute(
    "href",
    /\/review\?tab=documents$/,
  );
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
  await confirm.getByRole("button", { name: "キャンセル", exact: true }).click();
  await expect(confirm).toBeHidden();
  await expect(openDelete).toBeFocused();
});

test("適用前の負担割合を編集し、履歴を残して取り消せる", async ({ page }) => {
  const story = encodeURIComponent("画面-設定--allocation");
  await page.goto("/iframe.html?id=" + story + "&viewMode=story");
  await page.getByText("負担割合の履歴", { exact: true }).click();
  const edit = page.getByRole("button", { name: "2090-01-01の適用予定を編集" });
  await edit.click();
  await expect(page.getByLabel("適用開始日", { exact: true })).toHaveValue("2090-01-01");
  await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
  const editor = page.getByRole("dialog", { name: "適用予定を編集", exact: true });
  await editor.getByRole("button", { name: "キャンセル", exact: true }).click();
  await expect(edit).toBeFocused();
  await page.getByRole("button", { name: "2090-01-01の適用予定を取り消す" }).click();
  const confirm = page.getByRole("alertdialog", { name: "適用予定を取り消す" });
  await confirm.getByRole("button", { name: "取り消す", exact: true }).click();
  await expect(page.getByText("適用予定を取り消しました。")).toBeVisible();
  await expect(edit).toHaveCount(0);
  await expect(page.locator(`time[datetime="2090-01-01"]`)).toBeVisible();
});
