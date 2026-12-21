import { expect, test } from "@playwright/test";

test("オフラインで品目を訂正し、入力を失わず一度だけ送信待ちにできる", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 760 });
  await page.goto("/offline.html");
  const memberId = "offline-member";
  const householdId = "offline-household";
  await page.evaluate(
    async ({ member, household }) => {
      const { savePurchaseDraft } = await import("../src/shared/lib/purchase-storage.ts");
      const { writeOfflineDraftScope } = await import("../src/app/model/offline-draft-scope.ts");
      await savePurchaseDraft(member, household, {
        merchant: "テスト商店",
        occurredAt: "2026-02-03",
        recording: { payer: { kind: "SHARED" } },
        itemName: "",
        itemAmount: "",
        categoryId: "",
        items: [
          { key: "first", name: "パン", amount: "250", categoryId: "", allocations: [] },
          { key: "second", name: "お茶", amount: "150", categoryId: "", allocations: [] },
        ],
      });
      writeOfflineDraftScope(member, household);
      await navigator.serviceWorker.register("/service-worker.js");
      await navigator.serviceWorker.ready;
      if (!navigator.serviceWorker.controller) {
        await new Promise<void>((resolve) =>
          navigator.serviceWorker.addEventListener("controllerchange", () => resolve(), {
            once: true,
          }),
        );
      }
    },
    {
      member: memberId,
      household: householdId,
    },
  );

  await page.context().setOffline(true);
  await page.goto(`/households/${householdId}/new?offline=1`);
  await page.getByRole("textbox", { name: "店舗", exact: true }).press("Enter");
  await expect(page.locator("#offline-status")).toHaveText("保存しました");
  await expect(page.getByRole("button", { name: "送信待ちに追加" })).toBeVisible();
  await page.getByRole("button", { name: "品目 1 を削除" }).focus();
  await page.keyboard.press("Enter");
  const remaining = page
    .locator("#draft-items")
    .getByRole("textbox", { name: "品目名", exact: true });
  await expect(remaining).toBeFocused();
  await expect(remaining).toHaveValue("お茶");

  const total = page.locator("#draft-total-value");
  await expect(total).toHaveText("150円");
  await page.locator('[name="itemName"]').fill("りんご");
  await page.getByRole("button", { name: "品目を追加", exact: true }).click();
  const amount = page.locator('[name="itemAmount"]');
  await expect(amount).toBeFocused();
  await expect(amount).toHaveAttribute("aria-invalid", "true");
  await expect(remaining).toHaveCount(1);
  await expect(total).toHaveText("—");
  await amount.fill("１，１８０");
  await amount.press("Enter");
  await expect(remaining).toHaveCount(2);
  await expect(total).toHaveText("1,330円");

  await page.getByRole("button", { name: "送信待ちに追加" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("link", { name: "続けて入力" })).toBeFocused();

  await page.context().setOffline(false);
  await expect(page).toHaveURL(/\/new\?offline=1$/);
  await page.goto("/offline.html");
  const outbox = await page.evaluate(
    async ({ member, household }) => {
      const { listPurchaseOutbox } = await import("../src/shared/lib/purchase-storage.ts");
      return listPurchaseOutbox(member, household);
    },
    { member: memberId, household: householdId },
  );
  expect(outbox).toHaveLength(1);
  expect(outbox[0]?.input).toMatchObject({
    householdId,
    recording: { payer: { kind: "SHARED" } },
    items: [
      { name: "お茶", amountYen: 150 },
      { name: "りんご", amountYen: 1180 },
    ],
  });
});
