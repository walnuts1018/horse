import { expect, test } from "@playwright/test";

test("立替・入金・負担の差し引きを表示し、共用の差額を分離する", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--balances");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  const directions = outstanding.getByRole("list", { name: "メンバー間の未精算額" });
  await expect(directions.getByRole("listitem").first()).toHaveText(/太郎から花子へ.*￥500/);
  const members = page.getByRole("list", { name: "メンバー別の月間収支" });
  const member = members.getByRole("listitem").first();
  await member.locator("summary").click();
  await expect(member).toContainText("個人立替");
  await expect(member).toContainText("共用への入金");
  await expect(member).toContainText("負担額");
  await expect(page.getByText("共用の残り", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "確認待ちの購入" })).toBeVisible();
  await page.getByRole("button", { name: "前の月" }).click();
  await expect(directions.getByRole("listitem").first()).toHaveText(/太郎から花子へ.*￥500/);
  await expect(page.getByRole("button", { name: "月を締める" })).toHaveCount(0);
});

test("旧入金の再試行は既存の記録にだけ送信する", async ({ page }) => {
  const story = encodeURIComponent("画面-精算--legacy-pending-deposit");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  await expect(page.getByText("入金を記録しました", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "入金を再試行" })).toHaveCount(0);
});

test("別の操作による精算更新で月と編集中の送金を維持する", async ({ page }) => {
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-精算--live-balances")}&viewMode=story`,
  );
  const outstanding = page.getByRole("region", { name: "現在の未精算額" });
  const directions = outstanding.getByRole("list", { name: "メンバー間の未精算額" });
  const balance = directions.getByRole("listitem").first();
  await expect(balance).toContainText("￥600");
  const reviewLink = page.getByRole("link", { name: "確認待ちの購入" });
  const initialSearch = new URL((await reviewLink.getAttribute("href")) ?? "", page.url())
    .searchParams;
  expect(initialSearch.get("fromMonth")).toBe(initialSearch.get("toMonth"));

  await page.getByRole("button", { name: "前の月" }).click();
  const month = await page.getByLabel("月", { exact: true }).inputValue();
  await expect(reviewLink).toBeVisible();
  const olderSearch = new URL((await reviewLink.getAttribute("href")) ?? "", page.url())
    .searchParams;
  expect(olderSearch.get("fromMonth")).toBe(olderSearch.get("toMonth"));
  expect(olderSearch.get("fromMonth")).not.toBe(initialSearch.get("fromMonth"));
  await page.getByRole("button", { name: "送金を記録" }).click();
  const amount = page.getByRole("textbox", { name: "金額", exact: true });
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
  await expect(page.getByLabel("月", { exact: true })).toHaveValue(month);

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
  const form = page.locator(".settlement-transfer-entry-form");
  const from = form.getByRole("combobox", { name: "送金元" });
  const to = form.getByRole("combobox", { name: "送金先" });
  const date = form.getByLabel("送金日");
  const amount = form.getByRole("textbox", { name: "金額", exact: true });
  await expect(form.getByRole("combobox")).toHaveCount(2);
  await form.getByRole("button", { name: "送金元と送金先を入れ替える" }).click();
  await expect(from).toHaveValue("story-taro");
  await expect(to).toHaveValue("story-hanako");
  await date.fill("2026-12-10");
  await amount.fill("680");
  await page.getByRole("button", { name: "入力を閉じる" }).click();
  await page.getByRole("button", { name: "送金を記録", exact: true }).click();
  await expect(date).toHaveValue("2026-12-10");
  await expect(amount).toHaveValue("680");
  await form.getByRole("button", { name: "送金を記録", exact: true }).click();
  await expect(page.getByText("送金を記録しました", { exact: true })).toBeVisible();
});
