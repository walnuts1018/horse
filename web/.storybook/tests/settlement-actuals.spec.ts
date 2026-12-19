import { expect, test } from "@playwright/test";

test("立替・入金・負担の差し引きを表示し、共用の差額を分離する", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--balances");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const outstanding = page.getByRole("list", { name: "メンバー別の未精算額" });
  await expect(outstanding.getByRole("listitem").first()).toContainText("+￥500");
  const members = page.getByRole("list", { name: "メンバー別の月間収支" });
  const member = members.getByRole("listitem").first();
  await member.locator("summary").click();
  await expect(member).toContainText("個人立替");
  await expect(member).toContainText("共用への入金");
  await expect(member).toContainText("負担額");
  await expect(page.getByText("共用の残り", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "確認待ちの購入" })).toBeVisible();
  await page.getByRole("button", { name: "前の月" }).click();
  await expect(outstanding.getByRole("listitem").first()).toContainText("+￥500");
  await expect(page.getByRole("button", { name: "月を締める" })).toHaveCount(0);
});

test("旧入金の再試行は既存の記録にだけ送信する", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--legacy-pending-deposit");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  await expect(page.getByText("入金を記録しました", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "入金を再試行" })).toHaveCount(0);
});
