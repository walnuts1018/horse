import { expect, test } from "@playwright/test";

test("帳簿でメモと理由を区別し、画面内で閲覧・編集できる", async ({ page }) => {
  const id = encodeURIComponent("画面-帳簿--evidence-detail");
  await page.goto(`/iframe.html?id=${id}&viewMode=story`);
  const evidence = page.getByRole("region", { name: "メモ・添付" });
  await expect(evidence.getByText("購入メモの1行目 購入メモの2行目")).toBeVisible();
  await expect(evidence.getByText("関連付けの理由", { exact: true })).toBeVisible();
  await expect(evidence.getByRole("link", { name: /card|購入全体/ })).toHaveCount(0);
  await expect(evidence.getByText("カード明細", { exact: true })).toBeVisible();
  await evidence.getByText("保存元のテキスト", { exact: true }).click();
  await expect(evidence.getByText(/保存した明細テキスト/)).toBeVisible();

  await evidence.getByRole("button", { name: "メモを編集" }).click();
  const memo = evidence.getByRole("textbox", { name: "根拠メモ" });
  await expect(memo).toBeFocused();
  await memo.fill("訂正後のメモ\n末尾の行");
  await evidence.getByRole("button", { name: "メモを保存" }).click();
  await expect(evidence.getByText("訂正後のメモ 末尾の行")).toBeVisible();
  await expect(evidence.getByRole("button", { name: "メモを編集" })).toBeFocused();
  await expect(evidence.getByText("店舗名と金額が一致")).toBeVisible();

  await evidence.getByRole("button", { name: "理由を編集" }).click();
  const reason = evidence.getByRole("textbox", { name: "関連付けの理由" });
  await expect(reason).toBeFocused();
  await reason.fill("");
  await evidence.getByRole("button", { name: "理由を保存" }).click();
  await expect(evidence.getByRole("button", { name: "理由を追加" })).toBeVisible();
  await expect(evidence.getByText("店舗名と金額が一致")).toHaveCount(0);

  const width = page.viewportSize()!.width;
  await expect
    .poll(() => page.locator("html").evaluate((element) => element.scrollWidth))
    .toBeLessThanOrEqual(width);
  if (width === 390) {
    await page.setViewportSize({ width: 1280, height: 900 });
    const items = page.getByRole("heading", { name: "品目", exact: true });
    await expect
      .poll(async () => (await evidence.boundingBox())!.x - (await items.boundingBox())!.x)
      .toBeGreaterThan(0);
  }
});
