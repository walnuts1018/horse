import { expect, test } from "@playwright/test";

test("現在の未精算と月をまたいだ入出金を表示し、古い記録まで辿れる", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--balances");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  const directions = outstanding.getByRole("list", { name: "共用口座への入金の目安" });
  await expect(directions.getByRole("listitem").first()).toHaveText(/太郎が共用口座へ.*￥500/);
  await expect(page.getByText("共用口座の残り（記録上）", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "前の月" })).toHaveCount(0);
  await expect(page.getByText("月別の内訳", { exact: true })).toHaveCount(0);

  const history = page.getByRole("region", { name: "入出金履歴" });
  const december = history.getByRole("region", { name: "2026年12月" });
  await expect(december.getByText("共用への入金", { exact: true })).toBeVisible();
  await expect(
    history.getByRole("region", { name: "2026年11月" }).getByText("取消済み"),
  ).toBeVisible();
  await history.getByRole("button", { name: "さらに表示" }).click();
  await expect(history.getByRole("region", { name: "2026年10月" }).getByText("貸付")).toBeVisible();
  await expect(december.getByText("精算送金")).toBeVisible();
  await expect(history.getByRole("button", { name: "さらに表示" })).toHaveCount(0);
});

test("旧入金の再試行は既存の記録にだけ送信する", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--legacy-pending-deposit");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  await expect(page.getByText("入金を記録しました", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "入金を再試行" })).toHaveCount(0);
});

test("別の操作による精算更新で編集中の送金を維持する", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--live-balances")}&viewMode=story`,
  );
  const outstanding = page.getByRole("region", {
    name: "現在の未精算額",
    includeHidden: true,
  });
  const directions = outstanding.getByRole("list", {
    name: "共用口座への入金の目安",
    includeHidden: true,
  });
  const balance = directions.getByRole("listitem", { includeHidden: true }).first();
  await expect(balance).toContainText("￥600");
  await page.getByRole("button", { name: "送金を記録" }).click();
  const dialog = page.getByRole("dialog", { name: "送金を記録", exact: true });
  const amount = dialog.getByRole("textbox", { name: "金額", exact: true });
  await amount.fill("250");

  const settle = (netYen: number, type: string) =>
    page.evaluate(
      ([data, change]) => {
        window.dispatchEvent(new MessageEvent("horse:settlement-balance", { data }));
        window.dispatchEvent(
          new MessageEvent("horse:settlement-event", { data: JSON.stringify({ type: change }) }),
        );
      },
      [netYen, type] as const,
    );
  await settle(0, "transfer.recorded");
  await expect(outstanding.getByText("未精算なし", { exact: true })).toBeVisible();

  await page.evaluate(() => {
    document.body.dataset.settlementReads = "0";
    window.addEventListener("horse:read-settlement", () => {
      document.body.dataset.settlementReads = String(
        Number(document.body.dataset.settlementReads) + 1,
      );
    });
    window.dispatchEvent(new Event("horse:pause-settlement"));
  });
  await settle(450, "purchase.corrected");
  const body = page.locator("body");
  await expect(body).toHaveAttribute("data-settlement-reads", "1");
  await settle(300, "purchase.updated");
  await expect(outstanding.getByText("未精算なし", { exact: true })).toBeVisible();
  await page.evaluate(() => {
    const observed = document.querySelector(".settlement-statement:has(#settlement-now)");
    if (observed) {
      new MutationObserver(() => {
        if (observed.textContent.includes("￥450")) document.body.dataset.staleBalance = "true";
      }).observe(observed, { characterData: true, childList: true, subtree: true });
    }
    window.dispatchEvent(new Event("horse:resume-settlement"));
  });
  await expect(balance).toContainText("￥300");
  await expect(body).not.toHaveAttribute("data-stale-balance");
  await expect(amount).toHaveValue("250");
  await expect(page.getByLabel("月", { exact: true })).toHaveCount(0);

  await page.evaluate(() => {
    window.dispatchEvent(new MessageEvent("horse:settlement-balance", { data: 200 }));
    window.dispatchEvent(new Event("focus"));
  });
  await expect(balance).toContainText("￥200");
  await page.evaluate(() => {
    window.dispatchEvent(new MessageEvent("horse:settlement-balance", { data: 100 }));
    window.dispatchEvent(new Event("online"));
  });
  await expect(balance).toContainText("￥100");

  await page.evaluate(() => {
    window.dispatchEvent(new MessageEvent("horse:settlement-balance", { data: 50 }));
    window.dispatchEvent(new Event("horse:settlement-connect"));
  });
  await expect(balance).toContainText("￥50");
});

test("2人の送金を逆方向・過去の日付で記録し、入力を閉じても内容を保持する", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--member-transfer")}&viewMode=story`,
  );
  await page.getByRole("button", { name: "送金を記録", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "送金を記録", exact: true });
  const form = dialog.locator(".settlement-transfer-entry-form");
  const from = form.getByRole("combobox", { name: "送金元" });
  const to = form.getByRole("combobox", { name: "送金先" });
  const date = form.getByLabel("送金日");
  const amount = form.getByRole("textbox", { name: "金額", exact: true });
  const submit = form.getByRole("button", { name: "送金を記録", exact: true });
  await expect(submit).toBeDisabled();
  await expect(submit).toHaveAccessibleDescription("金額を入力してください。");
  await expect(form.getByText("金額を入力してください。")).toBeVisible();
  await expect(form.getByRole("combobox")).toHaveCount(2);
  await form.getByRole("button", { name: "送金元と送金先を入れ替える" }).click();
  await expect(from).toHaveValue("story-taro");
  await expect(to).toHaveValue("story-hanako");
  await date.fill("2026-12-10");
  await amount.fill("680");
  await dialog.getByRole("button", { name: "閉じる", exact: true }).click();
  await expect(dialog).toBeHidden();
  await page.getByRole("button", { name: "送金を記録", exact: true }).click();
  await expect(date).toHaveValue("2026-12-10");
  await expect(amount).toHaveValue("680");
  await expect(submit).toBeEnabled();
  await expect(form.getByText("金額を入力してください。")).toHaveCount(0);
  await submit.click();
  await expect(page.getByText("送金を記録しました", { exact: true })).toBeVisible();
});

test("確定分の共用入金を開き、確認して記録すると不足分だけ解消する", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--suggested-deposit")}&viewMode=story`,
  );
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  await expect(outstanding.getByText(/太郎が共用口座へ.*￥500/)).toBeVisible({
    timeout: 15_000,
  });
  await outstanding.getByRole("button", { name: "太郎の入金を記録" }).click();
  const dialog = page.getByRole("dialog", { name: "共用への入金" });
  await expect(dialog.getByRole("combobox", { name: "入金した人" })).toHaveValue("story-taro");
  await expect(dialog.getByRole("textbox", { name: "入金額" })).toHaveValue("500");
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(page.viewportSize()?.width ?? 320);
  await dialog.getByRole("button", { name: "入金を記録" }).click();
  await expect(outstanding.getByText("確定分の入金は不要です。")).toBeVisible();
  await expect(outstanding.getByText("共用口座の残り（記録上）")).toBeVisible();
  await outstanding.getByText("立替・過入金の差額").click();
  await expect(outstanding.getByRole("listitem").filter({ hasText: "花子" })).toContainText(
    "￥500",
  );
});
