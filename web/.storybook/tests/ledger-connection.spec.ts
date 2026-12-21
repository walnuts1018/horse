import { expect, test } from "@playwright/test";

const story = (name: string) =>
  `/iframe.html?id=${encodeURIComponent(`画面-帳簿のページング--${name}`)}&viewMode=story`;

test("帳簿の末尾に近づくと次の会計を自動で表示する", async ({ page }) => {
  await page.goto(story("purchases"));
  const lastRecord = page.getByText("店舗32", { exact: true });
  await expect(lastRecord).toBeAttached();
  await expect(page.getByText("店舗33", { exact: true })).toHaveCount(0);
  await lastRecord.evaluate((element) => element.scrollIntoView({ block: "end" }));
  await expect(page.getByText("店舗33", { exact: true })).toBeVisible();
  await expect(lastRecord).toBeVisible();
  await expect(
    page.getByRole("button", { name: /古い記録を読み込む|結果をさらに読み込む|取得を再試行/ }),
  ).toHaveCount(0);
});

test("品目の次ページ取得に失敗したら自動取得を止め、再試行できる", async ({ page }) => {
  await page.goto(story("items"));
  const lastItem = page.getByText("品目32", { exact: true });
  const total = page.getByText("33品目", { exact: true });
  await expect(total).toBeVisible();
  await expect(lastItem).toBeAttached();
  await lastItem.evaluate((element) => element.scrollIntoView({ block: "end" }));
  const retry = page.getByRole("button", { name: "取得を再試行" });
  await expect(retry).toBeVisible();
  await expect(page.getByText("品目33", { exact: true })).toHaveCount(0);
  await retry.click();
  await expect(page.getByText("品目33", { exact: true })).toBeVisible();
  await expect(total).toBeVisible();
  await expect(retry).toHaveCount(0);
});

const ledgerStory = (name: string) =>
  `/iframe.html?id=${encodeURIComponent(`画面-帳簿--${name}`)}&viewMode=story`;

test("絞り込みに一致しない会計を直リンクで開き、条件を保って戻る", async ({ page }) => {
  await page.goto(ledgerStory("direct-purchase"));
  const linked = page.getByRole("region", { name: "リンク先の会計" });
  const list = page.getByRole("region", { name: "帳簿一覧" });
  await expect(linked.getByText("食器用洗剤", { exact: true })).toBeVisible();
  await expect(list.getByRole("button", { name: /^駅前スーパー/ })).toBeVisible();
  await expect(list.getByRole("button", { name: /^ドラッグストア/ })).toHaveCount(0);
  await expect(page.getByRole("searchbox", { name: "店名・品名で検索" })).toHaveValue("牛乳");
  await linked.getByRole("button", { name: "帳簿一覧に戻る" }).press("Enter");
  await expect(page.getByText("食器用洗剤", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "帳簿一覧" })).toBeFocused();
  await expect(page.getByRole("button", { name: /^駅前スーパー/ })).toBeVisible();
});

test("見つからない会計から帳簿に戻れる", async ({ page }) => {
  await page.goto(ledgerStory("unavailable-direct-purchase"));
  await expect(page.getByText("会計を表示できません", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "帳簿一覧に戻る" }).click();
  await expect(page.getByText("会計を表示できません", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "帳簿一覧" })).toBeFocused();
  await expect(page.getByRole("searchbox", { name: "店名・品名で検索" })).toHaveValue("牛乳");
});
