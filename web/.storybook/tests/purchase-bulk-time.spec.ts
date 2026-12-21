import { expect, test } from "@playwright/test";

test("複数の確定済み会計は新しい時刻を比較してから一括承認する", async ({ page }) => {
  let applied = false;
  const entries = [
    ["proposal-b", "story-purchase-b", "駅前スーパー"],
    ["proposal-a", "story-purchase-a", "ドラッグストア"],
  ] as const;
  const preview = {
    preview_id: "time-preview",
    expires_at: "2027-01-01T01:00:00Z",
    conflicts: [],
    changes: entries.map(([proposal, purchase, merchant], index) => ({
      proposal_ids: [proposal],
      purchase_id: purchase,
      merchant,
      before_yen: 228,
      after_yen: 228,
      before_occurred_at: "2026-12-06T03:00:00Z",
      after_occurred_at: `2026-12-06T01:${20 + index}:00Z`,
    })),
    settlement_before: [],
    settlement_after: [],
  };
  await page.route("**/purchases/correction-proposals/draft-times", (route) => {
    const body: unknown = route.request().postDataJSON();
    expect(body).toMatchObject({
      reason: "レシートの時刻",
      corrections: expect.arrayContaining(
        entries.map(([, purchaseId], index) =>
          expect.objectContaining({
            purchaseId,
            occurredAt: expect.stringMatching(new RegExp(`T01:${20 + index}:00\\.000Z$`)),
          }),
        ),
      ),
    });
    return route.fulfill({
      json: {
        proposals: entries.map(([proposal_id, purchase_id]) => ({ proposal_id, purchase_id })),
      },
    });
  });
  await page.route("**/purchases/correction-proposals/preview", (route) => {
    expect(route.request().postDataJSON()).toMatchObject({
      proposal_ids: ["proposal-b", "proposal-a"],
    });
    return route.fulfill({ json: preview });
  });
  await page.route("**/purchases/correction-proposals/apply", (route) => {
    expect(route.request().postDataJSON()).toMatchObject({
      proposal_ids: ["proposal-b", "proposal-a"],
      preview_id: "time-preview",
    });
    applied = true;
    return route.fulfill({ json: preview });
  });
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-帳簿--recorded-purchases-initial") +
      "&viewMode=story",
  );
  const selection = page.getByRole("button", { name: "まとめて選択", exact: true });
  await expect(selection).toBeVisible();
  await selection.tap();
  await page.getByRole("checkbox", { name: /^駅前スーパー・.+を選択$/ }).check();
  await page.getByRole("checkbox", { name: /^ドラッグストア・.+を選択$/ }).check();
  await page.getByRole("button", { name: "時刻をまとめて訂正" }).click();
  const dialog = page.getByRole("alertdialog", { name: "時刻をまとめて訂正" });
  await dialog.locator("input[type=time]").first().fill("10:20");
  await dialog.locator("input[type=time]").last().fill("10:21");
  await dialog.getByLabel("訂正の理由").fill("レシートの時刻");
  await dialog.getByRole("button", { name: "変更内容を確認" }).click();
  await expect(dialog.getByText("精算額は変わりません。", { exact: false })).toBeVisible();
  await expect(dialog.getByText(/→ 10:20:00/)).toBeVisible();
  await expect(dialog.getByText(/→ 10:21:00/)).toBeVisible();
  expect(applied).toBe(false);
  const [accepted] = await Promise.all([
    page.waitForResponse(
      (response) =>
        response.url().endsWith("/purchases/correction-proposals/apply") &&
        response.request().method() === "POST",
    ),
    dialog.getByRole("button", { name: "訂正する" }).click(),
  ]);
  expect(accepted.ok()).toBe(true);
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("2件の会計の時刻を訂正しました。")).toBeVisible();
  await expect(selection).toBeVisible();
  expect(applied).toBe(true);
});
