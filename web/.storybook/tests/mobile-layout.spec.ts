import { expect, test } from "@playwright/test";
import { z } from "zod";

const storyIndex = z.object({
  entries: z.record(
    z.string(),
    z.object({
      id: z.string(),
      type: z.string(),
      importPath: z.string(),
    }),
  ),
});

test("月別支出グラフの棒とラベルがスマホ幅で縦にはみ出さない", async ({ page }) => {
  const story = encodeURIComponent("画面-支出内訳--with-activity");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const chart = page.getByRole("region", { name: "月別の支出グラフ" });
  const column = chart.locator(".category-month-column").first();
  await expect(column).toBeVisible();

  const layout = await column.evaluate((element) => {
    const bounds = element.getBoundingClientRect();
    const amount = element.querySelector("b")!.getBoundingClientRect();
    const stack = element.querySelector(".category-stack")!;
    const segments = Array.from(stack.children, (segment) =>
      Number.parseFloat(getComputedStyle(segment).height),
    );
    return {
      topOverflow: bounds.top - amount.top,
      stackHeight: Number.parseFloat(getComputedStyle(stack).height),
      segmentHeight: segments.reduce((total, height) => total + height, 0),
    };
  });
  expect(layout.topOverflow).toBeLessThanOrEqual(0);
  expect(layout.stackHeight).toBe(layout.segmentHeight);
});

test("全画面のストーリーがスマホ幅で横にはみ出さずに表示される", async ({ page, request }) => {
  const indexResponse = await request.get("/index.json");
  expect(indexResponse.ok()).toBeTruthy();
  const { entries } = storyIndex.parse(await indexResponse.json());
  const screens = Object.values(entries).filter(
    (entry) => entry.type === "story" && entry.importPath.startsWith("./.storybook/stories/"),
  );
  expect(new Set(screens.map((screen) => screen.importPath)).size).toBeGreaterThanOrEqual(9);

  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));

  for (const screen of screens) {
    await test.step(screen.id, async () => {
      errors.length = 0;
      await page.goto(`/iframe.html?id=${encodeURIComponent(screen.id)}&viewMode=story`);
      const root = page.locator("#storybook-root");
      await expect(root.locator(":scope > *").first()).toBeVisible();
      await expect(page.locator(".sb-errordisplay")).toBeHidden();
      if (screen.id.endsWith("--narrow-filters")) {
        const filters = page.getByRole("dialog", { name: "絞り込み" });
        await expect(filters.getByRole("button", { name: "閉じる", exact: true })).toBeVisible();
        await expect(filters.getByRole("button", { name: "適用", exact: true })).toBeInViewport({
          ratio: 1,
        });
      }

      const { contentWidth, viewportWidth } = await page.evaluate(() => ({
        contentWidth: document.documentElement.scrollWidth,
        viewportWidth: document.documentElement.clientWidth,
      }));
      expect.soft(contentWidth).toBeLessThanOrEqual(viewportWidth);
      expect.soft(errors).toEqual([]);
    });
  }
});

test("帳簿の絞り込みは一覧を動かさず、閉じると破棄され、適用すると反映される", async ({ page }) => {
  const story = encodeURIComponent("画面-帳簿--category-filters");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  const trigger = page.getByRole("button", { name: "絞り込み", exact: true });
  const dialog = page.getByRole("dialog", { name: "絞り込み" });
  const activeFilters = page.locator('fieldset[aria-label="適用中の条件"]');
  const purchaseList = page.locator(".ledger-list");
  await expect(purchaseList).toBeVisible();
  const initialY = (await purchaseList.boundingBox())?.y;
  await trigger.click();
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "今月", exact: true }).click();
  await expect(activeFilters).toHaveCount(0);
  await expect.poll(async () => (await purchaseList.boundingBox())?.y).toBe(initialY);
  const basis = dialog.getByRole("combobox", { name: "会計額の基準", exact: true });
  await basis.selectOption("effective");
  await dialog.getByLabel("下限", { exact: true }).fill("1000");
  await dialog.getByLabel("上限", { exact: true }).fill("500");
  await expect(dialog.getByRole("button", { name: "適用", exact: true })).toBeDisabled();
  await expect(dialog.getByText("上限は下限以上にしてください")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(trigger).toBeFocused();
  await expect(activeFilters).toHaveCount(0);

  await trigger.click();
  await expect(dialog.getByRole("button", { name: "今月", exact: true })).toHaveAttribute(
    "aria-pressed",
    "false",
  );
  await dialog.getByRole("button", { name: "今月", exact: true }).click();
  const category = dialog.getByRole("combobox", { name: "カテゴリ", exact: true });
  await expect(category.getByRole("option", { name: "食費の買い物" })).toHaveAttribute(
    "value",
    "story-food",
  );
  await category.selectOption({ label: "日用品の買い物" });
  await expect(basis).toHaveValue("");
  await basis.selectOption({ label: "調整後の会計額" });
  await dialog.getByLabel("下限", { exact: true }).fill("400");
  await dialog.getByRole("button", { name: "適用", exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(
    activeFilters.getByRole("button", { name: "カテゴリ: 日用品の買い物を解除" }),
  ).toBeVisible();
  await expect(
    activeFilters.getByRole("button", { name: "調整後の会計額: ￥400以上を解除" }),
  ).toBeVisible();
  await expect(purchaseList.getByText("ドラッグストア", { exact: true })).toBeVisible();
  await expect(purchaseList.getByText("駅前スーパー", { exact: true })).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("似た名前のカテゴリを新規品目と追加後の品目で区別し、選んだIDを送る", async ({ page }) => {
  const story = encodeURIComponent("画面-買い物を追加--category-choices");
  await page.goto(`/iframe.html?id=${story}&viewMode=story`);
  await expect(page.getByRole("combobox", { name: "店名" })).toHaveValue("カテゴリ確認店");
  await page.getByLabel("品名", { exact: true }).fill("テスト品目");
  await page.getByLabel("金額", { exact: true }).fill("120");
  const entryCategory = page.getByRole("combobox", { name: "新しい品目のカテゴリ" });
  await entryCategory.selectOption({ label: "食費の買い物" });
  await page.getByRole("button", { name: "品目を追加", exact: true }).click();
  const itemCategory = page.getByRole("combobox", { name: "カテゴリ", exact: true });
  await expect(itemCategory).toHaveValue("story-food");
  await itemCategory.selectOption({ label: "日用品の買い物" });
  await page.getByRole("button", { name: "記録する", exact: true }).click();
  await expect(page.getByRole("status", { name: "送信するカテゴリID" })).toHaveText("story-daily");
});
