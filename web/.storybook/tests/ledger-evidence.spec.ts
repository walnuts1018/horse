import { expect, test } from "@playwright/test";

test("帳簿でメモと理由を区別し、画面内で閲覧・編集できる", async ({ page }) => {
  const id = encodeURIComponent("画面-帳簿--evidence-detail");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const evidence = page.getByRole("region", { name: "メモ・添付" });
  const openMemo = evidence.getByRole("button", { name: /資料の詳細.*1件/ });
  await expect(openMemo).toBeVisible();
  await expect(evidence.getByRole("button", { name: /レシート画像/ })).toHaveCount(0);
  await expect(evidence.getByText(/購入メモの1行目/)).toHaveCount(0);
  await expect(evidence.getByText("関連付けの理由", { exact: true })).toHaveCount(0);
  await expect(evidence.getByRole("link", { name: /card|購入全体/ })).toHaveCount(0);
  await expect(evidence.getByText("カード明細", { exact: true })).toBeVisible();
  await evidence.getByText("保存元のテキスト", { exact: true }).click();
  await expect(evidence.getByText(/保存した明細テキスト/)).toBeVisible();

  const row = page.locator(".ledger-evidence");
  const closedHeight = (await row.boundingBox())!.height;
  await openMemo.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "資料の詳細" });
  await expect(dialog.getByText("購入メモの1行目 購入メモの2行目")).toBeVisible();
  await expect(dialog.getByText("関連付けの理由", { exact: true })).toBeVisible();
  expect((await row.boundingBox())!.height).toBe(closedHeight);

  await dialog.getByRole("button", { name: "資料のメモを編集" }).click();
  const memo = dialog.getByRole("textbox", { name: "資料のメモ" });
  await expect(memo).toBeFocused();
  await memo.fill("訂正後のメモ\n末尾の行");
  await expect(dialog.getByRole("button", { name: "閉じる" })).toBeDisabled();
  await dialog.getByRole("button", { name: "資料のメモを保存" }).click();
  await expect(dialog.getByText("訂正後のメモ 末尾の行")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "資料のメモを編集" })).toBeFocused();
  await expect(dialog.getByText("店舗名と金額が一致")).toBeVisible();

  await dialog.getByRole("button", { name: "関連付けの理由を編集" }).click();
  const reason = dialog.getByRole("textbox", { name: "関連付けの理由" });
  await expect(reason).toBeFocused();
  await reason.fill("");
  await dialog.getByRole("button", { name: "関連付けの理由を保存" }).click();
  await expect(dialog.getByRole("button", { name: "関連付けの理由を追加" })).toBeVisible();
  await expect(dialog.getByText("店舗名と金額が一致")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(evidence.getByRole("button", { name: /資料の詳細.*1件/ })).toBeFocused();

  const width = page.viewportSize()!.width;
  await expect
    .poll(() => page.locator("html").evaluate((element) => element.scrollWidth))
    .toBeLessThanOrEqual(width);
  if (width === 390) {
    await page.setViewportSize({ width: 1280, height: 900 });
    const items = page.getByRole("heading", { name: /^品目 1品目$/ });
    await expect(items).toBeVisible();
    await expect
      .poll(async () => (await evidence.boundingBox())!.x - (await items.boundingBox())!.x)
      .toBeGreaterThan(0);
  }
});

test("資料がなくても会計メモを書け、閉じた一覧では本文を出さない", async ({ page }) => {
  const id = encodeURIComponent("画面-帳簿--purchase-memo-only");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const panel = page.getByRole("region", { name: "メモ・添付" });
  await expect(panel.getByRole("button", { name: /資料の詳細/ })).toHaveCount(0);
  const memoButton = panel.getByRole("button", { name: /会計メモ/ });
  await memoButton.click();
  const dialog = page.getByRole("dialog", { name: "会計メモ" });
  await dialog.getByRole("button", { name: "会計メモを書く" }).click();
  const memo = dialog.getByRole("textbox", { name: "会計メモ" });
  await expect(memo).toBeFocused();
  await memo.fill("会計だけに付けるメモ\n翌月に確認");
  await dialog.getByRole("button", { name: "会計メモを保存" }).click();
  await expect(dialog.getByText("会計だけに付けるメモ 翌月に確認")).toBeVisible();
  await dialog.getByRole("button", { name: "閉じる" }).click();
  await expect(memoButton).toBeFocused();
  await expect(memoButton).toHaveText(/あり/);
  await expect(panel.getByText(/会計だけに付けるメモ/)).toHaveCount(0);
  await memoButton.click();
  await expect(dialog.getByText("会計だけに付けるメモ 翌月に確認")).toBeVisible();
});

test("帳簿から添付済みのレシート画像をその場で開く", async ({ page }) => {
  await page.route("**/documents/fixture-receipt-*/content", (route) =>
    route.fulfill({
      contentType: "image/png",
      body: Buffer.from(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aJ9sAAAAASUVORK5CYII=",
        "base64",
      ),
    }),
  );
  for (const { story, count } of [
    { story: "one-receipt-image", count: 1 },
    { story: "multiple-receipt-images", count: 2 },
  ]) {
    const id = encodeURIComponent(`画面-帳簿--${story}`);
    await page.goto(`/iframe.html?id=${id}&viewMode=story`);
    const trigger = page.getByRole("button", { name: /レシート画像/ });
    await trigger.click();
    const dialog = page.getByRole("dialog", { name: "レシート画像" });
    const name = `レシート${count}.png`;
    if (count === 2) {
      await expect(dialog.getByRole("img")).toHaveCount(0);
      await dialog.getByRole("button", { name }).click();
    }
    await expect(dialog.getByRole("img", { name })).toBeVisible();
    await expect(dialog.getByRole("link", { name: "ダウンロード" })).toHaveAttribute(
      "download",
      name,
    );
    await expect
      .poll(() => page.locator("html").evaluate((element) => element.scrollWidth))
      .toBeLessThanOrEqual(page.viewportSize()!.width);
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
  }
});
