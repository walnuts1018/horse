import { expect, test } from "@playwright/test";

test("会計ごとに異なる項目を編集し、確認後にまとめて訂正する", async ({ page }) => {
  const entries = [
    { id: "story-purchase-b", merchant: "駅前スーパー", item: "牛乳", amount: 228 },
    { id: "story-purchase-a", merchant: "ドラッグストア", item: "食器用洗剤", amount: 438 },
  ];
  const occurredAt = "2026-12-06T03:00:00Z";
  const preview = {
    preview_id: "field-preview",
    expires_at: "2027-01-01T01:00:00Z",
    conflicts: [],
    changes: entries.map(({ id, merchant, amount }) => ({
      proposal_ids: ["proposal-" + id],
      purchase_id: id,
      merchant,
      before_yen: amount,
      after_yen: amount,
      before_occurred_at: occurredAt,
      after_occurred_at: occurredAt,
    })),
    settlement_before: [],
    settlement_after: [],
  };
  let applied = false;
  await page.route("**/purchases/*/correction-baseline", (route) => {
    const entry = entries.find(({ id }) => route.request().url().includes(`/${id}/`));
    if (!entry) return route.fulfill({ status: 404 });
    return route.fulfill({
      json: {
        revision: 1,
        totalYen: entry.amount,
        payer: { kind: "SHARED" },
        memberAmounts: [],
        editable: {
          merchant: entry.merchant,
          occurredAt,
          datePrecision: "DATE_TIME",
          items: [
            {
              id: `${entry.id}-item`,
              name: entry.item,
              amountYen: entry.amount,
              categoryId: null,
              memberAllocations: [],
            },
          ],
        },
      },
    });
  });
  await page.route("**/purchases/correction-proposals/draft-fields", (route) => {
    expect(route.request().postDataJSON()).toMatchObject({
      reason: "レシートと一致させる",
      corrections: [
        { purchaseId: "story-purchase-b", expectedRevision: 1, patch: { merchant: "駅前食品店" } },
        {
          purchaseId: "story-purchase-a",
          expectedRevision: 1,
          patch: {
            items: [{ id: "story-purchase-a-item", name: "台所用洗剤" }],
          },
        },
      ],
    });
    return route.fulfill({
      json: {
        proposals: entries.map(({ id }) => ({ purchase_id: id, proposal_id: "proposal-" + id })),
      },
    });
  });
  await page.route("**/purchases/correction-proposals/preview", (route) => {
    expect(route.request().postDataJSON()).toMatchObject({
      proposal_ids: entries.map(({ id }) => "proposal-" + id),
    });
    return route.fulfill({ json: preview });
  });
  await page.route("**/purchases/correction-proposals/apply", (route) => {
    applied = true;
    expect(route.request().postDataJSON()).toMatchObject({
      proposal_ids: entries.map(({ id }) => "proposal-" + id),
      preview_id: "field-preview",
    });
    return route.fulfill({ json: preview });
  });
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-帳簿--recorded-purchases-initial") +
      "&viewMode=story",
  );
  const selection = page.getByRole("button", { name: "まとめて選択", exact: true });
  await selection.tap();
  await page.getByRole("checkbox", { name: /^駅前スーパー・.+を選択$/ }).check();
  await page.getByRole("checkbox", { name: /^ドラッグストア・.+を選択$/ }).check();
  await page.getByRole("button", { name: "項目をまとめて訂正" }).click();
  const dialog = page.getByRole("dialog", { name: "会計の一括訂正" });
  await dialog.getByLabel("編集する会計").selectOption("story-purchase-b");
  await dialog.getByRole("button", { name: "店舗を編集" }).click();
  await dialog.getByLabel("店舗", { exact: true }).fill("駅前食品店");
  await dialog.getByLabel("編集する会計").selectOption("story-purchase-a");
  await dialog.getByRole("button", { name: "食器用洗剤の品名を編集" }).click();
  await dialog.getByRole("textbox", { name: "食器用洗剤の品名", exact: true }).fill("台所用洗剤");
  await dialog.getByLabel("訂正理由").fill("レシートと一致させる");
  await dialog.getByRole("button", { name: "2件の変更を確認" }).click();
  const approval = page.getByRole("dialog", { name: "一括訂正の確認" });
  await expect(approval.getByText("駅前スーパー → 駅前食品店")).toBeVisible();
  await expect(approval.getByText("食器用洗剤 → 台所用洗剤")).toBeVisible();
  await expect(approval.getByRole("heading", { name: "精算への影響" })).toBeVisible();
  expect(applied).toBe(false);
  const [accepted] = await Promise.all([
    page.waitForResponse(
      (response) =>
        response.url().endsWith("/purchases/correction-proposals/apply") &&
        response.request().method() === "POST",
    ),
    approval.getByRole("button", { name: "2件を訂正する" }).click(),
  ]);
  expect(accepted.ok()).toBe(true);
  await expect(approval).toHaveCount(0);
  await expect(page.getByText("2件の会計を訂正しました。")).toBeVisible();
  await expect(selection).toBeVisible();
  expect(applied).toBe(true);
});
