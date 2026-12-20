import { expect, test } from "@playwright/test";

test("前の検索語が反映される前に元の語へ戻しても最後の入力を適用する", async ({ page }) => {
  await page.clock.install();
  await page.goto("/iframe.html?id=pages-ledger-filters--delayed-search&viewMode=story");
  const input = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const filters = page.getByRole("group", { name: "適用中の条件" });
  const rice = filters.getByRole("button", { name: "検索: 米を解除" });
  const bread = filters.getByRole("button", { name: "検索: パンを解除" });
  await expect(rice).toBeVisible();

  await input.fill("パン");
  await input.press("Enter");
  await input.fill("米");
  await page.clock.runFor(180);
  await expect(bread).toBeVisible();
  await expect(input).toHaveValue("米");
  await page.clock.runFor(400);
  await expect(rice).toBeVisible();
  await expect(input).toBeFocused();
});

test("取り消した検索と同じ語をEnterで再試行できる", async ({ page }) => {
  await page.goto("/iframe.html?id=pages-ledger-filters--cancelled-search&viewMode=story");
  const input = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const filters = page.getByRole("group", { name: "適用中の条件" });
  await expect(filters.getByRole("button", { name: "検索: 米を解除" })).toBeVisible();

  await input.fill("パン");
  await input.press("Enter");
  await expect(filters.getByRole("button", { name: "検索: 米を解除" })).toBeVisible();
  await expect(input).toHaveValue("パン");
  await input.press("Enter");
  await expect(filters.getByRole("button", { name: "検索: パンを解除" })).toBeVisible();
  await expect(input).toBeFocused();
});

test("店舗別の条件で0件になっても一覧からすべての条件を解除できる", async ({ page }) => {
  await page.goto("/iframe.html?id=画面-帳簿--empty-merchant-search&viewMode=story");
  await expect(page.getByText("条件に一致する買い物がありません")).toBeVisible();
  const filters = page.getByRole("group", { name: "適用中の条件" });
  await expect(filters.getByRole("button", { name: "店舗: 閉店した店舗を解除" })).toBeVisible();
  await expect(filters.getByRole("button", { name: "確定のみを解除" })).toBeVisible();

  await page.getByRole("button", { name: "絞り込みを解除", exact: true }).press("Enter");
  await expect(page.getByText("駅前スーパー", { exact: true })).toBeVisible();
  await expect(filters).not.toBeVisible();
  const filterButton = page.getByRole("button", { name: "絞り込み", exact: true });
  await expect(filterButton).toBeFocused();
  await filterButton.click();
  await expect(page.getByRole("combobox", { name: "基準", exact: true })).toHaveValue("");
});
