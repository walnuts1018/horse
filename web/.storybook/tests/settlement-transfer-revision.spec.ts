import { expect, test } from "@playwright/test";

test("精算履歴から入金を訂正し、取消も明示操作で行える", async ({ page }) => {
  const submitted: unknown[] = [];
  await page.route("**/transfers/*/revision", async (route) => {
    submitted.push(route.request().postDataJSON());
    await route.fulfill({ json: { revision: 2 } });
  });
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-精算--balances") + "&viewMode=story",
  );
  const edit = page.getByRole("button", { name: "共用への入金の操作" });
  await edit.click();
  await page.getByRole("menuitem", { name: "編集" }).click();
  const dialog = page.getByRole("alertdialog", { name: "入出金を編集" });
  await expect(dialog.getByLabel("金額（円）")).toHaveValue("2100");
  await expect(dialog.getByLabel("メモ")).toHaveValue("共用口座");
  await expect(dialog.getByRole("button", { name: "変更を確認" })).toBeDisabled();
  await dialog.getByLabel("金額（円）").fill("2400");
  await dialog.getByLabel("変更の理由").fill("明細と照合");
  await dialog.getByRole("button", { name: "変更を確認" }).click();
  await expect(dialog.getByText(/2,400/)).toBeVisible();
  await expect(dialog.getByText("変更前", { exact: true })).toBeVisible();
  await expect(dialog.getByText("変更後", { exact: true })).toBeVisible();
  await expect(dialog.getByText("明細と照合", { exact: true })).toBeVisible();
  expect(submitted).toHaveLength(0);
  await dialog.getByRole("button", { name: "保存" }).click();
  await expect(dialog).toBeHidden();
  expect(submitted[0]).toMatchObject({
    action: "update",
    expected_revision: 1,
    replacement: { amount_yen: 2400, description: "共用口座" },
  });
  await page.getByRole("button", { name: "精算送金の操作" }).click();
  await page.getByRole("menuitem", { name: "記録を取り消す" }).click();
  const cancel = page.getByRole("alertdialog", { name: "入出金の記録を取り消す" });
  await expect(cancel.getByRole("button", { name: "記録を取り消す" })).toBeDisabled();
  await cancel.getByLabel("取消理由").fill("誤登録");
  await cancel.getByRole("button", { name: "記録を取り消す" }).click();
  await expect(cancel).toBeHidden();
  expect(submitted[1]).toMatchObject({ action: "cancel", replacement: null });
});

test("入出金の訂正が競合したら古い版を保存せず履歴へ戻る", async ({ page }) => {
  let submitted = 0;
  await page.route("**/transfers/*/revision", async (route) => {
    submitted += 1;
    await route.fulfill({ status: 409, json: { error: "revision conflict" } });
  });
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-精算--balances") + "&viewMode=story",
  );
  const edit = page.getByRole("button", { name: "共用への入金の操作" });
  await edit.click();
  await page.getByRole("menuitem", { name: "編集" }).click();
  const dialog = page.getByRole("alertdialog", { name: "入出金を編集" });
  await dialog.getByLabel("金額（円）").fill("2400");
  await dialog.getByLabel("変更の理由").fill("明細と照合");
  await dialog.getByRole("button", { name: "変更を確認" }).click();
  const save = dialog.getByRole("button", { name: "保存", exact: true });
  await save.click();
  await expect(save).toBeDisabled();
  const reload = dialog.getByRole("button", { name: "履歴を更新" });
  await expect(reload).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  await expect(edit).toBeFocused();
  expect(submitted).toBe(1);
});
