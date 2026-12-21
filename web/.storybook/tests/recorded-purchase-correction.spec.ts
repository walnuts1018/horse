import { expect, test } from "@playwright/test";

test("会計の訂正は現在値から始まり、理由だけ・元に戻した内容は確認できない", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--recorded");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const trigger = page.getByRole("button", { name: "会計を訂正" });
  const before = await trigger.boundingBox();
  expect(before).toMatchObject({ width: 44, height: 44 });
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await expect(dialog.getByLabel("訂正後の合計", { exact: true })).toHaveValue("100");
  await expect(dialog.getByRole("combobox", { name: /^支払元/ })).toHaveValue(
    "member:story-hanako",
  );
  await expect(dialog.getByRole("spinbutton", { name: "花子", exact: true })).toHaveValue("100");
  await expect(dialog.getByRole("spinbutton", { name: "太郎", exact: true })).toHaveValue("0");
  expect(await page.locator('button[aria-label="会計を訂正"]').boundingBox()).toEqual(before);

  const next = dialog.getByRole("button", { name: "確認", exact: true });
  await dialog.getByLabel("訂正理由").fill("領収書に合わせる");
  await expect(next).toBeDisabled();
  await dialog.getByLabel("訂正後の合計", { exact: true }).fill("120");
  await expect(next).toBeEnabled();
  await dialog.getByLabel("訂正後の合計", { exact: true }).fill("100");
  await expect(next).toBeDisabled();
  await dialog.getByRole("combobox", { name: /^支払元/ }).selectOption("shared");
  await next.click();
  const confirmation = page.getByRole("dialog", { name: "訂正内容の確認" });
  await expect(confirmation.getByText("花子 → 共用")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(1);
  await confirmation.getByRole("button", { name: "戻る" }).click();
  await dialog.getByRole("button", { name: "キャンセル" }).click();
  await page.getByRole("button", { name: "破棄する" }).click();
  await expect(trigger).toBeFocused();
});

test("以前に訂正した会計では実効値を読み、過去の比率を推測しない", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--with-history");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  await page.getByRole("button", { name: "会計を訂正" }).click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await expect(dialog.getByLabel("訂正後の合計", { exact: true })).toHaveValue("80");
  await expect(dialog.getByRole("combobox", { name: /^支払元/ })).toHaveValue("shared");
  await expect(dialog.getByText(/[¥￥]47/)).toBeVisible();
  await expect(dialog.getByRole("spinbutton", { name: "花子", exact: true })).toHaveCount(0);
  await dialog.getByRole("button", { name: "負担割合を指定する" }).click();
  await expect(dialog.getByRole("spinbutton", { name: "花子", exact: true })).toHaveValue("");
  await dialog.getByRole("radio", { name: "時刻だけ" }).check();
  await expect(dialog.getByLabel("訂正後の合計")).toHaveCount(0);
  await expect(dialog.getByLabel("日付", { exact: true })).toHaveCount(0);
  const time = dialog.getByLabel("時刻", { exact: true });
  await expect(time).toHaveValue("");
  await dialog.getByLabel("訂正理由").fill("領収書に合わせる");
  const next = dialog.getByRole("button", { name: "確認", exact: true });
  await expect(next).toBeDisabled();
  await time.fill("12:45");
  await expect(next).toBeEnabled();
  await dialog.getByRole("button", { name: "時刻を消す", exact: true }).click();
  await expect(time).toHaveValue("");
  await expect(next).toBeDisabled();
});

test("明細の訂正は選んだ項目だけ編集し、試算を確かめてから適用する", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--detailed");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const trigger = page.getByRole("button", { name: "会計を訂正" });
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await expect(dialog.getByText("サンプル店", { exact: true })).toBeVisible();
  await expect(dialog.getByLabel("店舗", { exact: true })).toHaveCount(0);
  const items = dialog.getByRole("region", { name: "品目", exact: true });
  const item = items
    .locator("summary")
    .filter({ has: page.getByText("合成品目", { exact: true }) });
  const editPrice = items.getByRole("button", { name: "合成品目の金額を編集", exact: true });
  await expect(editPrice).toHaveCount(0);
  await item.click();
  await editPrice.click();
  const amount = dialog.getByRole("spinbutton", { name: "合成品目の金額", exact: true });
  await expect(amount).toBeFocused();
  await expect(amount).toHaveValue("100");
  await expect(dialog.getByLabel("合成品目の品名", { exact: true })).toHaveCount(0);
  await dialog.getByLabel("訂正理由").fill("領収書に合わせる");
  const next = dialog.getByRole("button", { name: "確認", exact: true });
  await expect(next).toBeDisabled();
  await amount.fill("120");
  await items.getByRole("button", { name: "合成品目のカテゴリを編集" }).click();
  const category = items.getByRole("combobox", { name: "合成品目のカテゴリ" });
  await expect(category.getByRole("option", { name: "食費の買い物" })).toHaveAttribute(
    "value",
    "story-food",
  );
  await category.selectOption({ label: "日用品の買い物" });
  const bulk = dialog.getByRole("button", { name: "全品目の負担割合を揃える" });
  await bulk.click();
  const memberWeights = dialog.getByRole("group", { name: "全品目に適用する負担割合" });
  await expect(memberWeights.getByRole("spinbutton").first()).toBeFocused();
  await dialog.getByRole("button", { name: "品目別の負担割合に戻す" }).click();
  await expect(bulk).toBeFocused();
  await expect(amount).toHaveValue("120");
  await next.click();
  const confirmation = page.getByRole("dialog", { name: "訂正内容の確認" });
  await expect(confirmation.getByText(/100 → .*120/)).toBeVisible();
  await expect(confirmation.getByRole("region", { name: "精算への影響" })).toBeVisible();
  await confirmation.getByRole("button", { name: "訂正する", exact: true }).click();
  await expect(confirmation).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("確定済み会計の数量と追加品目を、精算の試算後に適用する", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--detailed");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  await page.getByRole("button", { name: "会計を訂正" }).click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await dialog.locator("summary").filter({ hasText: "合成品目" }).click();
  await dialog.getByRole("button", { name: "合成品目の数量・印字単価を編集" }).click();
  const quantity = dialog.getByLabel("合成品目の数量", { exact: true });
  await expect(quantity).toHaveValue("1");
  await quantity.fill("2");
  await dialog.getByRole("button", { name: "品目を追加", exact: true }).click();
  await dialog.getByLabel("追加品目 1の品名", { exact: true }).fill("追加した品目");
  await dialog.getByLabel("追加品目 1の金額", { exact: true }).fill("30");
  await dialog
    .getByLabel("追加品目 1のカテゴリ", { exact: true })
    .selectOption({ label: "日用品の買い物" });
  await dialog.getByLabel("訂正理由").fill("レシートの品目を記録");
  await dialog.getByRole("button", { name: "確認", exact: true }).click();
  const preview = page.getByRole("dialog", { name: "訂正内容の確認" });
  await expect(preview.getByText("1 個 → 2 個", { exact: true })).toBeVisible();
  await expect(preview.getByRole("heading", { name: "追加した品目を追加" })).toBeVisible();
  await expect(preview.getByText("日用品の買い物", { exact: true })).toBeVisible();
  await expect(preview.getByText(/190 → .*220/)).toBeVisible();
  await expect(preview.getByRole("region", { name: "精算への影響" })).toBeVisible();
  await preview.getByRole("button", { name: "訂正する", exact: true }).click();
  await expect(preview).toHaveCount(0);
});

test("帳簿は調整後の負担と登録時の品目配分を区別する", async ({ page }) => {
  const id = encodeURIComponent("画面-帳簿--adjusted-purchases");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const row = page.getByRole("button", { name: /^合成カフェ/ });
  await expect(row.getByText(/支払い 太郎/)).toBeVisible();
  await expect(row.getByText(/負担 太郎 [¥￥]1,116/)).toBeVisible();
  await expect(row.getByText(/花子|372|744/)).toHaveCount(0);
  const unadjusted = page.getByRole("button", { name: /^ドラッグストア/ });
  await expect(unadjusted.getByText(/支払い 共用/)).toBeVisible();

  await row.click();
  await expect(page.getByRole("heading", { name: /^登録時の品目/ })).toBeVisible();
  const history = page.locator(".ledger-correction-history");
  await expect(history.getByText("登録時の支払い 共用口座")).toBeHidden();
  await history.locator("summary").click();
  await expect(history.getByText("登録時の支払い 共用口座")).toBeVisible();
  await expect(page.getByText(/登録時の負担 花子 [¥￥]372 · 太郎 [¥￥]744/)).toBeVisible();
  await expect(row.getByText(/負担 太郎 [¥￥]1,116/)).toBeVisible();
});

test("締め済み会計は品目取消の理由を確認でき、別の訂正は続けられる", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--closed-purchase");
  await page.goto("/iframe.html?id=" + id + "&viewMode=story");
  await page.getByRole("button", { name: "会計を訂正" }).click();
  const editor = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  const cancellation = editor.locator("summary").filter({ hasText: "品目を取り消す" });
  const blocked = editor.getByText("締め済みの期間のため、品目は取り消せません。");
  await expect(blocked).toBeHidden();
  await cancellation.focus();
  await page.keyboard.press("Enter");
  await expect(blocked).toBeVisible();
  await cancellation.tap();
  await expect(blocked).toBeHidden();
  await expect(editor.getByRole("button", { name: "取消内容を確認" })).toHaveCount(0);
  await editor.getByLabel("訂正後の合計").fill("120");
  await editor.getByLabel("訂正理由").fill("実際の支払額を訂正");
  await editor.getByRole("button", { name: "確認", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "訂正内容の確認" })).toBeVisible();
});

test("確定品目の取消は対象・合計・精算への影響を示し、確認するまで適用しない", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--detailed");
  await page.goto("/iframe.html?id=" + id + "&viewMode=story");
  const trigger = page.getByRole("button", { name: "会計を訂正" });
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await dialog.locator("summary").filter({ hasText: "品目を取り消す" }).click();
  await dialog.getByRole("combobox", { name: "取り消す品目" }).selectOption("other-item");
  await dialog.getByLabel("取消理由").fill("対象外の支出を取り消す");
  let applyCount = 0;
  await page.route("**/purchases/correction-proposals/apply", (route) => {
    applyCount += 1;
    expect(route.request().postDataJSON()).toMatchObject({
      proposal_ids: ["fixture-proposal"],
      preview_id: "fixture-preview",
    });
    return route.fulfill({
      json: {
        preview_id: "fixture-preview",
        expires_at: "2099-01-01T00:00:00Z",
        conflicts: [],
        changes: [],
        settlement_before: [],
        settlement_after: [],
      },
    });
  });
  await dialog.getByRole("button", { name: "取消内容を確認" }).click();
  const confirmation = page.getByRole("dialog", { name: "訂正内容の確認" });
  await expect(confirmation.getByText(/別の品目.*を取り消す/)).toBeVisible();
  await expect(confirmation.getByText(/190 → .*100/)).toBeVisible();
  await expect(confirmation.getByLabel("会計の負担額").getByText(/90 → .*0/)).toBeVisible();
  await expect(confirmation.getByRole("region", { name: "精算への影響" })).toBeVisible();
  expect(applyCount).toBe(0);
  const applied = page.waitForResponse((response) =>
    new URL(response.url()).pathname.endsWith("/correction-proposals/apply"),
  );
  await confirmation.getByRole("button", { name: "品目を取り消す", exact: true }).click();
  expect((await applied).ok()).toBe(true);
  expect(applyCount).toBe(1);
  await expect(confirmation).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("会計の調整後も品目名だけ訂正でき、金額やカテゴリを変更しない", async ({ page }) => {
  const id = encodeURIComponent("画面-会計の訂正--with-history");
  await page.goto("/iframe.html?id=" + id + "&viewMode=story");
  await page.getByRole("button", { name: "会計を訂正" }).click();
  const dialog = page.getByRole("dialog", { name: "会計の訂正", exact: true });
  await dialog.getByRole("radio", { name: "品目名", exact: true }).check();
  await expect(dialog.getByRole("button", { name: "合成品目のカテゴリを編集" })).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "合成品目の金額を編集" })).toHaveCount(0);
  await dialog.getByRole("button", { name: "合成品目の品名を編集" }).click();
  const item = dialog.getByRole("textbox", { name: "合成品目の品名" });
  await expect(item).toHaveValue("合成品目");
  await item.fill("訂正した品目");
  await dialog.getByLabel("訂正理由").fill("レシートの品名を確認");
  const checkChanges = dialog.getByRole("button", { name: "確認", exact: true });
  const preview = page.getByRole("dialog", { name: "訂正内容の確認" });
  await checkChanges.click();
  await expect(
    dialog.getByText("品目の変更内容を取得できませんでした。確認をやり直してください。"),
  ).toBeVisible();
  await expect(preview).toHaveCount(0);
  await checkChanges.click();
  await expect(preview.getByText("合成品目 → 訂正した品目")).toBeVisible();
  await expect(preview.getByText(/[¥￥]80 → [¥￥]80/)).toBeVisible();
  await expect(preview.getByText("精算額に変更はありません。")).toBeVisible();
  await preview.getByRole("button", { name: "訂正する", exact: true }).click();
  await expect(preview).toHaveCount(0);
});
