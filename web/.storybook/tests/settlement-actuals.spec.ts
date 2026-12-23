import { expect, test } from "@playwright/test";

test("現在の未精算と月をまたいだ入出金を表示し、古い記録まで辿れる", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--balances");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  const directions = outstanding.getByRole("list", { name: "共用口座への入金の目安" });
  await expect(directions.getByRole("listitem").first()).toHaveText(/太郎が共用口座へ.*￥500/, {
    timeout: 15_000,
  });
  await expect(page.getByText("共用口座の残り（記録上）", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "前の月" })).toHaveCount(0);
  await expect(page.getByText("月別の内訳", { exact: true })).toHaveCount(0);

  const history = page.getByRole("region", { name: "入出金履歴" });
  const kind = history.getByRole("combobox", { name: "入出金の種類で絞り込む" });
  await expect(kind).toHaveValue("");
  const fits = await kind.evaluate((select: HTMLSelectElement) => {
    const style = getComputedStyle(select);
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d");
    if (!context) return false;
    context.font = style.font;
    const label = select.selectedOptions[0]?.textContent ?? "";
    return (
      context.measureText(label).width <=
      select.clientWidth - parseFloat(style.paddingInlineStart) - parseFloat(style.paddingInlineEnd)
    );
  });
  expect(fits).toBe(true);
  const loans = page.getByRole("region", { name: "貸付残高" });
  const [loanPanel, historyPanel] = await Promise.all([loans.boundingBox(), history.boundingBox()]);
  if (!loanPanel || !historyPanel) throw new Error("Settlement panels are not visible");
  expect(loanPanel.y - historyPanel.y - historyPanel.height).toBeGreaterThanOrEqual(12);
  const december = history.getByRole("region", { name: "2026年12月" });
  await expect(december.getByText("共用への入金", { exact: true })).toBeVisible();
  await expect(history.getByRole("region", { name: "2026年11月" })).toHaveCount(0);
  const auditTrigger = history.getByRole("button", { name: "取消履歴" });
  await auditTrigger.scrollIntoViewIfNeeded();
  await expect(history.getByRole("region", { name: "2026年10月" }).getByText("貸付")).toBeVisible();
  await expect(history.getByText("￥900", { exact: true })).toHaveCount(0);
  await expect(december.getByText("精算送金")).toBeVisible();

  await auditTrigger.click();
  const audit = page.getByRole("dialog", { name: "入出金の取消履歴" });
  const november = audit.getByRole("region", { name: "2026年11月" });
  await expect(november.getByText("￥400", { exact: true })).toBeVisible();
  await expect(audit.getByRole("region", { name: "2026年10月" }).getByText("￥900")).toBeVisible();
  await expect(audit.getByText("貸付", { exact: true })).toHaveCount(0);
  await audit.getByRole("button", { name: "閉じる" }).click();
  await expect(audit).toBeHidden();
  await expect(auditTrigger).toBeFocused();
});

test("入出金の再取得中に末尾まで進んでも、過去の履歴を自動で読み込む", async ({ page }) => {
  await page.setViewportSize({ width: page.viewportSize()!.width, height: 240 });
  await page.addInitScript(() => {
    window.addEventListener("horse:activity-refresh-paused", () => {
      document.body.dataset.activityRefresh = "paused";
    });
    window.addEventListener("horse:read-activity-page", () => {
      document.body.dataset.activityPageRequests = String(
        Number(document.body.dataset.activityPageRequests ?? 0) + 1,
      );
    });
  });
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--activity-refresh")}&viewMode=story`,
  );
  const body = page.locator("body");
  const history = page.getByRole("region", { name: "入出金履歴" });
  const loan = history.getByRole("region", { name: "2026年10月" }).getByText("貸付");
  await expect(body).toHaveAttribute("data-activity-refresh", "paused");
  await expect(
    history.getByRole("region", { name: "2026年12月" }).getByText("共用への入金", { exact: true }),
  ).toBeVisible();
  await expect(loan).toHaveCount(0);
  const historyEnd = history.getByRole("button", { name: "取消履歴" });
  await historyEnd.scrollIntoViewIfNeeded();
  await historyEnd.evaluate(
    (element) =>
      new Promise<void>((resolve) => {
        const observer = new IntersectionObserver((entries) => {
          if (!entries.some(({ isIntersecting }) => isIntersecting)) return;
          observer.disconnect();
          requestAnimationFrame(() => resolve());
        });
        observer.observe(element);
      }),
  );
  await expect(body).not.toHaveAttribute("data-activity-page-requests");
  await page.evaluate(() => window.dispatchEvent(new Event("horse:resume-activity-refresh")));
  await expect(loan).toBeVisible();
  await expect(body).toHaveAttribute("data-activity-page-requests", "1");
});

test("入金額と未確認分を比較でき、直接送金の残りの入金先も確認できる", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--pending-purchases")}&viewMode=story`,
  );
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  const plan = outstanding.getByRole("list", { name: "共用口座への入金の目安" });
  await expect(plan).toBeVisible({ timeout: 15_000 });
  await expect(plan).toContainText("太郎が共用口座へ入金");
  await expect(plan).toContainText(/確定分.*￥500/);
  await expect(plan).toContainText(/未確認分を含む.*￥900/);
  await expect(
    outstanding.getByRole("link", { name: "支払い元が未確認の会計 精算対象外" }),
  ).toHaveAttribute("href", expect.stringContaining("payerFilter=UNKNOWN"));
  await expect(outstanding.getByText(/共用口座の不足/)).toBeVisible();
  await expect(outstanding.getByRole("list", { name: "入金に代わる送金先と金額" })).toBeHidden();
  await outstanding.getByText("個人へ直接送金する場合").click();
  const alternate = outstanding.getByRole("list", { name: "入金に代わる送金先と金額" });
  await expect(alternate.getByRole("listitem")).toHaveText([
    "太郎から花子へ￥200",
    "太郎から共用口座へ￥300",
  ]);
  await expect(outstanding.getByRole("listitem").filter({ hasText: "花子" })).toHaveCount(1);
  await outstanding.getByText("負担より多く支払った額").click();
  await expect(outstanding.getByRole("listitem").filter({ hasText: /^花子/ })).toContainText(
    "￥200",
  );
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(page.viewportSize()?.width ?? 320);
});

test("入出金の絞り込みを0件から解除でき、登録済みの条件はダイアログを閉じても残る", async ({
  page,
}) => {
  const story = encodeURIComponent("画面-精算--balances");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const history = page.getByRole("region", { name: "入出金履歴" });
  const trigger = history.getByRole("button", { name: "絞り込み", exact: true });
  const dialog = page.getByRole("dialog", { name: "入出金の絞り込み" });
  const amount = dialog.getByLabel("金額(円)");
  const apply = dialog.getByRole("button", { name: "適用" });
  await trigger.click();
  await amount.fill("１２，３０");
  await apply.click();
  await expect(amount).toBeFocused();
  await expect(amount).toHaveAccessibleDescription("金額は1円以上の整数で入力してください。");
  await amount.fill("￥１，２３０円");
  await apply.click();
  await expect(dialog).toBeHidden();
  await expect(history.getByText("条件に一致する履歴はありません")).toBeVisible();
  await expect(trigger).toHaveAccessibleDescription("￥1,230");

  await trigger.click();
  await expect(amount).toHaveValue("1230");
  await amount.fill("600");
  await dialog.getByRole("button", { name: "閉じる", exact: true }).click();
  await expect(trigger).toBeFocused();
  await expect(history.getByText("条件に一致する履歴はありません")).toBeVisible();
  await history.getByRole("button", { name: "￥1,230を解除" }).click();
  await expect(trigger).toBeFocused();
  await expect(history.getByRole("listitem").filter({ hasText: "精算送金" }).first()).toBeVisible();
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
  const amount = dialog.getByRole("textbox", { name: "金額 円", exact: true });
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
  const recordLoan = page.getByRole("button", { name: "貸付を記録", exact: true });
  await expect(page.getByText("貸付はまだありません", { exact: true })).toBeVisible();
  await expect(recordLoan).toHaveCount(1);
  await expect(recordLoan).toBeEnabled();
  await page.getByRole("button", { name: "送金を記録", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "送金を記録", exact: true });
  const form = dialog.locator(".settlement-transfer-entry-form");
  const from = form.getByRole("combobox", { name: "送金元" });
  const to = form.getByRole("combobox", { name: "送金先" });
  const date = form.getByLabel("送金日");
  const amount = form.getByRole("textbox", { name: "金額 円", exact: true });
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
  const description = form.getByRole("textbox", { name: "メモ 任意" });
  await description.fill("送金の下書き");
  await dialog.getByRole("button", { name: "閉じる", exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(recordLoan).toBeDisabled();
  await expect(recordLoan).toHaveAccessibleDescription("入力中の送金を再開してください。");
  await page.getByRole("button", { name: "送金の入力を再開", exact: true }).click();
  await expect(description).toHaveValue("送金の下書き");
  await expect(date).toHaveValue("2026-12-10");
  await expect(amount).toHaveValue("680");
  await expect(submit).toBeEnabled();
  await expect(form.getByText("金額を入力してください。")).toHaveCount(0);
  await submit.click();
  await expect(page.getByText("送金を記録しました", { exact: true })).toBeVisible();
});

test("確定分の共用入金を記録し、失敗後もメモを保つ", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--deposit-memo-retry")}&viewMode=story`,
  );
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  await expect(
    outstanding.getByRole("listitem").filter({ hasText: "太郎が共用口座へ入金" }),
  ).toContainText("￥500", {
    timeout: 15_000,
  });
  await outstanding.getByRole("button", { name: "太郎の入金を記録" }).click();
  const dialog = page.getByRole("dialog", { name: "共用への入金" });
  await expect(dialog.getByRole("combobox", { name: "入金した人" })).toHaveValue("story-taro");
  await expect(dialog.getByRole("textbox", { name: "入金額（円）" })).toHaveValue("500");
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(page.viewportSize()?.width ?? 320);
  const memo = dialog.getByRole("textbox", { name: "メモ" });
  await memo.fill(" 12月分を入金 ");
  const record = dialog.getByRole("button", { name: "入金を記録" });
  await record.click();
  await expect(dialog.getByText("入金を記録できませんでした。")).toBeVisible();
  await expect(memo).toHaveValue(" 12月分を入金 ");
  await record.click();
  await expect(dialog).toBeHidden();
  const queued = page.getByRole("list", { name: "未送信の入金" });
  await expect(queued.getByText("12月分を入金")).toBeVisible();
  await queued.getByRole("button", { name: "入金を再試行" }).click();
  await expect(outstanding.getByText("確定分の入金は不要です。")).toBeVisible();
  await expect(outstanding.getByText("共用口座の残り（記録上）")).toBeVisible();
  await outstanding.getByText("負担より多く支払った額").click();
  await expect(outstanding.getByRole("listitem").filter({ hasText: "花子" })).toContainText(
    "￥500",
  );
});

test("メモだけの入金を1人家計簿の入金案から再開する", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--single-member-deposit")}&viewMode=story`,
  );
  const deposits = page.getByRole("region", { name: "共用への入金" });
  const dialog = page.getByRole("dialog", { name: "共用への入金" });
  await deposits.getByRole("button", { name: "別の入金を記録" }).click();
  const memo = dialog.getByRole("textbox", { name: "メモ" });
  await memo.fill("次の入金");
  await dialog.getByRole("button", { name: "閉じる" }).click();
  await expect(dialog).toBeHidden();
  await page.getByRole("button", { name: "太郎の入金を記録" }).click();
  await expect(memo).toHaveValue("次の入金");
  await dialog.getByRole("button", { name: "閉じる" }).click();
  await expect(dialog).toBeHidden();
  await deposits.getByRole("button", { name: "入金の入力を再開" }).click();
  await expect(memo).toHaveValue("次の入金");
});
