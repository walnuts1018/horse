import { expect, test } from "@playwright/test";

test("支出の割合、負の金額、未確認と帳簿の絞り込み", async ({ page }) => {
  await page.goto("/iframe.html?id=画面-支出分析--monthly&viewMode=story");
  await expect(page.getByRole("heading", { name: "分析", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "確定のみ" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  const food = page.getByRole("link", { name: /^食費/ });
  await expect(food).toContainText("75%");
  await expect(food).toContainText(/[-−]￥/);
  await expect(food).toHaveAttribute(
    "href",
    /fromMonth=2027-01.*categoryFilter=food.*spendingScope=CONFIRMED/,
  );
  await expect(page.getByRole("link", { name: /^長いカテゴリ/ })).toContainText("25%");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth),
  ).toBeLessThanOrEqual(0);

  await page.getByRole("button", { name: "未確認を含む" }).click();
  await expect(food).toContainText("60%");
  await expect(
    page.getByRole("link", { name: "品目のない未確認の会計1件は集計外" }),
  ).toHaveAttribute("href", /fromMonth=2027-01.*reviewStatusFilter=PENDING/);
  const all = page.getByRole("button", { name: "すべてのカテゴリ" });
  await all.click();
  const categories = page.getByRole("dialog", { name: "2027年1月のカテゴリ" });
  await expect(categories.getByRole("link", { name: /^食費/ })).toContainText(/[-−]￥/);
  await expect(categories.getByRole("link", { name: /^未分類/ })).toHaveAttribute(
    "href",
    /categoryFilter=__uncategorized.*spendingScope=INCLUDING_PENDING/,
  );
  await page.keyboard.press("Escape");
  await expect(all).toBeFocused();
  const december = page.getByRole("button", { name: /^2026年12月のカテゴリ/ });
  await december.focus();
  await page.keyboard.press("Enter");
  const months = page.getByRole("dialog", { name: "2026年12月のカテゴリ" });
  await expect(months.getByRole("link", { name: /^未分類/ })).toContainText("1,200");
  await expect(months.getByRole("link", { name: /^未分類/ })).toHaveAttribute(
    "href",
    /fromMonth=2026-12.*categoryFilter=__uncategorized.*spendingScope=INCLUDING_PENDING/,
  );
  await page.keyboard.press("Escape");
  await expect(december).toBeFocused();
  const bar = december.locator("..").locator(".spending-trajectories");
  const bounds = await bar.boundingBox();
  if (!bounds) throw new Error("The December bar is not visible");
  await page.touchscreen.tap(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
  await months.getByRole("button", { name: "この月の分析" }).click();
  await expect(
    page.getByRole("button", { name: "表示する月を選ぶ（2026年12月）", exact: true }),
  ).toBeVisible();
  await expect(months).toBeHidden();
  const refund = page
    .getByRole("region", { name: "カテゴリ別" })
    .getByRole("link", { name: /^未分類/ });
  await expect(refund).toContainText("1,200");
  await expect(refund).toContainText(/[-−]￥/);
  await expect(refund).not.toContainText("—");
  await page.getByRole("button", { name: "翌月", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "表示する月を選ぶ（2027年1月）", exact: true }),
  ).toBeVisible();

  await page.getByRole("button", { name: "表示する月を選ぶ（2027年1月）" }).click();
  const picker = page.getByRole("dialog", { name: "表示する月を選ぶ" });
  await picker.getByRole("textbox", { name: "年" }).fill("２０２６");
  await picker.getByRole("combobox", { name: "月" }).selectOption("12");
  await picker.getByRole("button", { name: "表示", exact: true }).click();
  await expect(picker).toBeHidden();
  await expect(page.getByRole("button", { name: "表示する月を選ぶ（2026年12月）" })).toBeFocused();
});
