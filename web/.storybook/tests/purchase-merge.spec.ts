import { expect, test } from "@playwright/test";

test("統合先を選び、精算と既存の訂正案への影響を確認してから統合する", async ({ page }) => {
  const selection = {
    destination: { purchase_id: "two", revision: 2 },
    sources: [{ purchase_id: "one", revision: 1 }],
  };
  let execution: unknown;
  await page.route("**/purchases/merge/preview", async (route) => {
    expect(route.request().postDataJSON()).toMatchObject(selection);
    execution = {
      selection: { ...selection, household_id: "story-household", occurred_at: null },
      expected: {
        occurred_at: "2026-12-01T01:00:00Z",
        date_precision: "DATE_TIME",
        total_yen: 300,
        member_amounts: {},
        item_count: 2,
        affected_proposal_ids: ["existing-correction"],
        evidence_count: 1,
        evidence_fingerprint: "fingerprint",
      },
      idempotency_key: "test",
      summary: "Merge preview",
    };
    await route.fulfill({ json: { execution_arguments: execution } });
  });
  let submitted = false;
  await page.route("**/purchases/merge", async (route) => {
    expect(route.request().postDataJSON()).toEqual(execution);
    submitted = true;
    await route.fulfill({ json: { purchase_id: "two", revision: 3 } });
  });

  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("確認操作-会計の統合--confirmed") + "&viewMode=story",
  );
  await page.getByRole("button", { name: "会計を統合" }).click();
  const dialog = page.getByRole("alertdialog", { name: "会計の統合" });
  await dialog.getByLabel("統合先").selectOption("two");
  await dialog.getByRole("button", { name: "統合内容を確認" }).click();
  await expect(dialog.getByText("精算額は変わりません。", { exact: false })).toBeVisible();
  await expect(dialog.getByText(/300.*2品目/)).toBeVisible();
  await expect(dialog.getByText("既存の訂正提案1件", { exact: false })).toBeVisible();
  expect(submitted).toBe(false);
  await dialog.getByRole("button", { name: "統合する" }).click();
  await expect(page.getByText("会計を1件に統合しました。")).toBeVisible();
  expect(submitted).toBe(true);
});
