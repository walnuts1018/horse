import { expect, test } from "@playwright/test";

test("金額順に確定し、次の取引へ進んだあと元に戻せる", async ({ page }) => {
  await page.goto("/iframe.html?id=" + encodeURIComponent("画面-確認--mobile") + "&viewMode=story");
  const first = page.getByRole("heading", { name: "中央市場" });
  await expect(first).toBeVisible();
  await expect(page.getByRole("region", { name: "レシート・添付" })).toHaveCount(0);
  const confirm = page.getByRole("button", { name: "確定", exact: true });
  const batch = page.getByRole("button", { name: /件を一括確定/ });
  const confirmBox = (await confirm.boundingBox())!;
  const batchBox = (await batch.boundingBox())!;
  expect(batchBox.y).toBeGreaterThanOrEqual(confirmBox.y + confirmBox.height);
  expect(await page.locator("html").evaluate((el) => el.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
  await page.getByRole("button", { name: "確定", exact: true }).click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeFocused();
  const restore = page.getByRole("button", { name: "中央市場の取引を未確認に戻す" });
  expect((await restore.boundingBox())!.height).toBeGreaterThanOrEqual(44);
  await restore.click();
  await expect(first).toBeVisible();
});

test("別の端末で未確認に戻した取引が件数と一覧に戻る", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--external-reopen") + "&viewMode=story",
  );
  await expect(page.getByRole("heading", { name: "中央市場", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "確定", exact: true }).click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeFocused();
  await expect(page.getByText("未確認 1件", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "中央市場の取引を未確認に戻す" })).toBeVisible();

  await page.getByRole("button", { name: "別の端末で未確認に戻す" }).click();
  await expect(page.getByRole("heading", { name: "再確認する中央市場" })).toBeVisible();
  await expect(page.getByText("未確認 2件", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: /取引を未確認に戻す$/ })).toHaveCount(0);

  await page.getByRole("button", { name: "確定", exact: true }).click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeFocused();
  const restore = page.getByRole("button", { name: "再確認する中央市場の取引を未確認に戻す" });
  await expect(restore).toHaveCount(1);
  await restore.click();
  await expect(page.getByRole("heading", { name: "再確認する中央市場" })).toBeVisible();
});

test("一括確定の前に件数・合計・未精算額を表示する", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--estimate") + "&viewMode=story",
  );
  await page.getByRole("button", { name: /件を一括確定/ }).click();
  const modal = page.getByRole("alertdialog", { name: "2件を確定" });
  await expect(modal.getByText(/合計 .*4,080/)).toBeVisible();
  await expect(modal.getByText(/.0 → .2,040/)).toBeVisible();
  await expect(modal.getByRole("button", { name: "キャンセル" })).toBeFocused();
  await modal.getByRole("button", { name: "キャンセル" }).click();
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
});

test("確認画面は購読停止を表示し、タブ復帰で取引を取り直す", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--reconnect") + "&viewMode=story",
  );
  const previous = page.getByRole("heading", { name: "駅前スーパー" });
  await expect(previous).toBeVisible({ timeout: 15_000 });
  await page.evaluate(() => window.dispatchEvent(new Event("horse:review-disconnect")));
  const reconnect = page.getByRole("button", { name: "再接続" });
  await expect(reconnect).toBeVisible();
  await expect(page.getByRole("heading", { name: "復帰後の店" })).toHaveCount(0);
  await page.evaluate(() => {
    window.addEventListener(
      "horse:review-refetch",
      () => {
        document.body.dataset.reviewRefetch = "started";
      },
      { once: true },
    );
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.locator("body")).toHaveAttribute("data-review-refetch", "started");
  await expect(previous).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event("horse:review-release")));
  await expect(page.getByRole("heading", { name: "復帰後の店" })).toBeVisible();
  await expect(reconnect).toHaveCount(0);
});

test("未確認の取引を削除し、削除済みから戻す", async ({ page }) => {
  await page.goto("/iframe.html?id=" + encodeURIComponent("画面-確認--mobile") + "&viewMode=story");
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
  await page.getByRole("button", { name: "確認のその他の操作" }).click();
  await page.getByRole("menuitem", { name: "削除", exact: true }).click();
  await page
    .getByRole("alertdialog", { name: "この取引を削除しますか？" })
    .getByRole("button", { name: "削除する" })
    .click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeFocused();
  await page.getByText("削除済み (1件)", { exact: true }).click();
  await page.getByRole("button", { name: "未確認に戻す" }).click();
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
});

test("保存済みの削除は画面を開き直しても戻せる", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--with-deleted") + "&viewMode=story",
  );
  await page.reload();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeVisible();
  await page.getByText("削除済み (1件)", { exact: true }).click();
  await page.getByRole("button", { name: "未確認に戻す" }).click();
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
});

const evidenceStory =
  "/iframe.html?id=" + encodeURIComponent("画面-確認--with-evidence") + "&viewMode=story";

test("取引と品目のメモ・本人申告・外部参照・推定を確認画面で読める", async ({ page }) => {
  const base = { mimeType: "text/plain", sourceKind: "other" };
  const externalUrl = "https://not-fetched.invalid/" + "long".repeat(30);
  const externalRequests: string[] = [];
  page.on("request", (request) => {
    if (request.url().startsWith("https://not-fetched.invalid/"))
      externalRequests.push(request.url());
  });
  await page.route("**/purchases/large/evidence", (route) =>
    route.fulfill({
      json: {
        evidence: [
          {
            ...base,
            documentId: "note",
            itemId: "large-item",
            inline: { kind: "text", text: "5kgを注文" },
          },
          {
            ...base,
            documentId: "claim",
            inline: { kind: "personal_statement", text: "二人分をまとめて購入" },
            observation: {
              origin: "mcp",
              rationale: "家族カードの記載と一致",
              confidence: "medium",
            },
          },
          { ...base, documentId: "url", inline: { kind: "url", text: externalUrl } },
          {
            ...base,
            documentId: "reference",
            inline: { kind: "external_reference", text: "外部明細\n番号123" },
          },
          { ...base, documentId: "receipt", mimeType: "application/pdf", filename: "領収書.pdf" },
        ],
      },
    }),
  );
  await page.goto(evidenceStory);
  const region = page.getByRole("region", { name: "レシート・添付" });
  await expect(region.getByRole("article").filter({ hasText: "5kgを注文" })).toContainText("お米");
  await expect(region.getByRole("article").filter({ hasText: "本人申告" })).not.toContainText(
    "お米",
  );
  await expect(region.getByText("二人分をまとめて購入", { exact: true })).toBeVisible();
  await expect(region.getByText("推定(中)", { exact: true })).toBeVisible();
  await expect(region.getByText("家族カードの記載と一致", { exact: true })).toBeVisible();
  await expect(region.getByText("外部参照", { exact: true })).toBeVisible();
  await expect(region.getByText("外部明細 番号123", { exact: true })).toBeVisible();
  await expect(region.getByText(externalUrl, { exact: true })).toBeVisible();
  await expect(region.getByRole("link")).toHaveCount(1);
  await expect(region.getByRole("link", { name: "領収書.pdfを別タブで開く" })).toHaveAttribute(
    "href",
    "/documents/receipt/content",
  );
  expect(externalRequests).toEqual([]);
  expect(await page.locator("html").evaluate((el) => el.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
});

test("添付のアクセスが失効すると、取得済みの本文を表示しない", async ({ page }) => {
  let status = 200;
  await page.route("**/purchases/large/evidence", (route) =>
    route.fulfill({
      status,
      json: {
        evidence: [
          {
            documentId: "private",
            mimeType: "text/plain",
            sourceKind: "other",
            inline: { kind: "personal_statement", text: "非公開メモ" },
          },
        ],
      },
    }),
  );
  await page.goto(evidenceStory);
  await expect(page.getByText("非公開メモ", { exact: true })).toBeVisible();
  status = 404;
  await page.getByRole("button", { name: "確定", exact: true }).click();
  await expect(page.getByRole("heading", { name: "駅前店" })).toBeVisible();
  await page.getByRole("button", { name: "中央市場の取引を未確認に戻す" }).click();
  await expect(
    page.getByRole("alert").filter({ hasText: "添付を取得できませんでした。" }),
  ).toBeVisible();
  await expect(page.getByText("非公開メモ", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "会計を編集", exact: true })).toBeDisabled();
});

test("根拠メモの版が競合しても自分の入力と原本を保ち、最新版を見て再保存できる", async ({
  page,
}) => {
  let serverMemo = { text: "編集前の根拠", revision: 1, editable: true, maxLength: 16_000 };
  await page.route("**/purchases/large/evidence", (route) =>
    route.fulfill({
      json: {
        evidence: [
          {
            documentId: "note",
            mimeType: "text/plain",
            sourceKind: "other",
            inline: { kind: "text", text: "原本のテキスト" },
            memo: serverMemo,
          },
          {
            documentId: "receipt",
            mimeType: "application/pdf",
            sourceKind: "other",
            filename: "領収書.pdf",
          },
        ],
      },
    }),
  );
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--with-editable-memo") + "&viewMode=story",
  );
  const attachment = page.getByRole("region", { name: "レシート・添付" });
  const edit = attachment.getByRole("button", { name: "メモを編集" });
  await expect(edit).toHaveCount(1);
  await edit.focus();
  await page.keyboard.press("Enter");
  const draft = attachment.getByRole("textbox", { name: "根拠メモ" });
  await expect(draft).toBeFocused();
  await expect(draft).toHaveValue("編集前の根拠");
  await draft.fill("保存したい根拠メモ");
  serverMemo = { ...serverMemo, text: "別の端末で保存した根拠", revision: 2 };
  await attachment.getByRole("button", { name: "メモを保存", exact: true }).click();
  await expect(attachment.getByText("別の端末で保存した根拠", { exact: true })).toBeVisible();
  await expect(draft).toHaveValue("保存したい根拠メモ");
  await expect(page.getByRole("button", { name: "確定", exact: true })).toHaveCount(0);
  await attachment.getByRole("button", { name: "入力した内容で保存" }).click();
  await expect(edit).toBeFocused();
  await attachment.locator("summary").getByText("メモ", { exact: true }).click();
  await expect(attachment.getByText("保存したい根拠メモ", { exact: true })).toBeVisible();
  await expect(attachment.getByRole("link", { name: "領収書.pdfを別タブで開く" })).toHaveAttribute(
    "href",
    "/documents/receipt/content",
  );
  expect(await page.locator("html").evaluate((el) => el.scrollWidth)).toBeLessThanOrEqual(
    page.viewportSize()!.width,
  );
});

test("確認画面を開いたまま別の端末で更新された根拠メモを編集開始時に取得する", async ({ page }) => {
  let memo = { text: "開いた時のメモ", revision: 1, editable: true, maxLength: 16_000 };
  await page.route("**/purchases/large/evidence", (route) =>
    route.fulfill({
      json: {
        evidence: [
          {
            documentId: "note",
            mimeType: "text/plain",
            sourceKind: "other",
            inline: { kind: "text", text: "原本のテキスト" },
            memo,
          },
        ],
      },
    }),
  );
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--with-editable-memo") + "&viewMode=story",
  );
  const attachment = page.getByRole("region", { name: "レシート・添付" });
  await expect(attachment.getByText("開いた時のメモ", { exact: true })).toBeHidden();
  await attachment.locator("summary").getByText("メモ", { exact: true }).click();
  await expect(attachment.getByText("開いた時のメモ", { exact: true })).toBeVisible();
  memo = { ...memo, text: "他の端末で更新されたメモ", revision: 2 };
  await attachment.getByRole("button", { name: "メモを編集" }).click();
  await expect(attachment.getByRole("textbox", { name: "根拠メモ" })).toHaveValue(
    "他の端末で更新されたメモ",
  );
});

test("支払い元が未確認なら、理由の説明を探さず選択画面を開ける", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--missing-payer") + "&viewMode=story",
  );
  await expect(page.getByRole("button", { name: "確定", exact: true })).toHaveCount(0);
  const edit = page.getByRole("button", { name: "支払い元を選ぶ", exact: true });
  await edit.focus();
  await page.keyboard.press("Enter");
  const editor = page.getByRole("dialog", { name: "支払い元を選ぶ" });
  const payer = editor.getByLabel("支払元", { exact: true });
  await expect(payer).toBeVisible();
  await payer.selectOption({ label: "花子" });
  await page.keyboard.press("Escape");
  const discard = page.getByRole("alertdialog", { name: "編集内容を破棄しますか？" });
  await discard.getByRole("button", { name: "編集を続ける" }).click();
  await expect(payer.locator("option:checked")).toHaveText("花子");
  await editor.getByRole("button", { name: "閉じる", exact: true }).click();
  await discard.getByRole("button", { name: "破棄する" }).click();
  await expect(editor).toBeHidden();
  await expect(edit).toBeFocused();
});

test("次のページを待たずに取引を確認でき、一括確定の対象が分かる", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--first-page-only") + "&viewMode=story",
  );
  await expect(page.getByRole("heading", { name: "中央市場" })).toBeVisible();
  await expect(page.getByText("未確認 124件")).toBeVisible();
  await expect(page.getByRole("button", { name: "2件を一括確定" })).toBeEnabled();
  await expect(page.getByRole("button", { name: "確定", exact: true })).toBeEnabled();
});

test("除外済みと照合済みを明示的に未照合に戻し、版が変わった操作は再確認する", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-確認--exclude-statement-line") +
      "&viewMode=story",
  );
  const unmatched = page.getByRole("button", { name: "未照合", exact: true });
  await expect(unmatched).toHaveAttribute("aria-pressed", "true", { timeout: 20_000 });
  const exclude = page.getByRole("button", { name: "「駅前書店」の明細を照合から除外" });
  await exclude.click();
  const exclusion = page.getByRole("dialog", { name: "照合から除外" });
  await expect(exclusion.getByText("駅前書店", { exact: true })).toBeVisible();
  await exclusion.getByLabel("除外の理由").fill("購入対象外");
  await exclusion.getByRole("button", { name: "除外する", exact: true }).click();
  await expect(exclusion).toBeHidden();
  await expect(page.getByText("未照合の明細はありません")).toBeVisible();
  await page.getByRole("button", { name: "除外済み", exact: true }).click();
  const ignored = page.getByRole("region", { name: "除外済み" });
  await expect(ignored.getByText("駅前書店", { exact: true })).toBeVisible();
  await expect(ignored.getByText("購入対象外")).toBeVisible();
  await expect(exclude).toHaveCount(0);
  await expect(page.getByRole("button", { name: "照合・紐付け" })).toHaveCount(0);

  await page.getByRole("button", { name: "照合済み", exact: true }).click();
  const matched = page.getByRole("region", { name: "照合済み" });
  await expect(matched.getByText("照合先: 会計の中央薬局")).toBeVisible();
  const openUnlink = matched.getByRole("button", { name: "未照合に戻す" });
  await openUnlink.click();
  const unlink = page.getByRole("alertdialog", { name: "この明細を未照合に戻しますか？" });
  await page.keyboard.press("Escape");
  await expect(unlink).toBeHidden();
  await expect(openUnlink).toBeFocused();
  await openUnlink.click();
  await unlink.getByRole("button", { name: "未照合に戻す" }).click();
  await expect(unlink).toBeHidden();
  const changed = matched.getByRole("alert").filter({ hasText: "明細が更新されました" });
  await expect(changed).toBeVisible();
  await expect(changed.locator("..")).toBeFocused();
  await openUnlink.click();
  await unlink.getByRole("button", { name: "未照合に戻す" }).click();
  await expect(unlink).toBeHidden();
  await expect(matched.getByText("該当する明細がありません。")).toBeVisible();
  await expect(matched.getByText("未照合に戻しました。").locator("..")).toBeFocused();
  await expect(matched.getByText("中央薬局", { exact: true })).toHaveCount(0);

  await unmatched.click();
  await expect(unmatched).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText("中央薬局", { exact: true })).toBeVisible();
  await expect(page.getByText("駅前書店", { exact: true })).toHaveCount(0);

  await page.getByRole("button", { name: "除外済み", exact: true }).click();
  const openRestore = ignored.getByRole("button", { name: "未照合に戻す" });
  await openRestore.click();
  const restore = page.getByRole("alertdialog", { name: "この明細を未照合に戻しますか？" });
  const confirmRestore = restore.getByRole("button", { name: "未照合に戻す" });
  await restore.getByRole("button", { name: "キャンセル" }).click();
  await expect(restore).toBeHidden();
  await expect(openRestore).toBeFocused();

  await openRestore.click();
  await confirmRestore.click();
  await expect(restore.getByRole("alert")).toContainText(
    "未照合に戻せませんでした。もう一度お試しください。",
  );
  await expect(confirmRestore).toBeEnabled();
  await confirmRestore.click();
  await expect(restore).toBeHidden();
  const restoreConflict = ignored.getByRole("alert").filter({ hasText: "明細が更新されました" });
  await expect(restoreConflict.locator("..")).toBeFocused();
  await expect(ignored.getByText("購入対象外")).toBeVisible();

  await openRestore.click();
  await confirmRestore.click();
  await expect(restore).toBeHidden();
  await expect(ignored.getByText("未照合に戻しました。").locator("..")).toBeFocused();
  await expect(ignored.getByText("該当する明細がありません。")).toBeVisible();

  await unmatched.click();
  await expect(page.getByText("駅前書店", { exact: true })).toBeVisible();
  await expect(page.getByText("購入対象外")).toHaveCount(0);
});

test("退会者の負担を残し、変更時は保存する現役分だけをプレビューする", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-確認--with-former-burden") + "&viewMode=story",
  );
  await page.getByRole("button", { name: "会計を編集", exact: true }).click();
  const item = page.getByRole("group", { name: "品目 1" });
  await item.getByText("負担割合", { exact: true }).click();
  const weight = item.getByRole("spinbutton", { name: /花子/ });
  await expect(item.getByText(/2,000/)).toHaveCount(2);

  await weight.fill("2");
  await expect(item.getByText(/4,000/)).toBeVisible();
  await expect(item.getByText("退会済みのメンバー").locator("..").getByRole("status")).toHaveText(
    /0$/,
  );
  await page.getByRole("button", { name: "変更を保存" }).click();
  await expect(weight).toHaveCount(0);
});

test("確認画面で数量を訂正し、既存の印字単価を消せる", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=" +
      encodeURIComponent("画面-確認--with-editable-measures") +
      "&viewMode=story",
  );
  await page.getByRole("button", { name: "会計を編集", exact: true }).click();
  const item = page.getByRole("group", { name: "品目 1" });
  await item.getByText("数量・印字単価", { exact: true }).click();
  const quantity = item.getByRole("textbox", { name: "お米の数量", exact: true });
  await expect(quantity).toHaveValue("1/2");
  await quantity.fill("1.25");
  for (const label of ["印字単価", "単価の基準量", "単価の単位"]) {
    await item.getByRole("textbox", { name: "お米の" + label, exact: true }).fill("");
  }
  await page.getByRole("button", { name: "変更を保存" }).click();
  await expect(quantity).toHaveCount(0);
});
