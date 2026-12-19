import { expect, test, type Page } from "@playwright/test";

const openStory = (page: Page, id: string) =>
  page.goto(`/iframe.html?id=${encodeURIComponent(id)}&viewMode=story`);

async function swipe(page: Page, from: { x: number; y: number }, to: { x: number; y: number }) {
  const session = await page.context().newCDPSession(page);
  try {
    await session.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [from] });
    for (let step = 1; step <= 4; step += 1) {
      await session.send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [
          {
            x: Math.round(from.x + ((to.x - from.x) * step) / 4),
            y: Math.round(from.y + ((to.y - from.y) * step) / 4),
          },
        ],
      });
    }
    await session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } finally {
    await session.detach();
  }
}

test("帳簿の購入と品目をスワイプとタップで切り替える", async ({ page }) => {
  await openStory(page, "画面-帳簿--mobile");
  const purchase = page.getByRole("button", { name: "購入", exact: true });
  const items = page.getByRole("button", { name: "品目", exact: true });
  await expect(purchase).toHaveAttribute("aria-pressed", "true");
  const panel = await page.locator(".swipe-tab-panel").boundingBox();
  if (!panel) throw new Error("帳簿の表示領域がありません");
  const y = Math.round(panel.y + panel.height - 20);
  await swipe(page, { x: 235, y }, { x: 90, y });
  await expect(items).toHaveAttribute("aria-pressed", "true");
  await purchase.tap();
  await expect(purchase).toHaveAttribute("aria-pressed", "true");
  await expect(items).toHaveAttribute("aria-pressed", "false");
});

test("確認の縦スクロールと画面端のジェスチャーではタブを変えない", async ({ page }) => {
  await openStory(page, "画面-確認--swipeable");
  const selected = page.locator(".review-tabs [aria-current=page]");
  const panel = await page.locator(".swipe-tab-panel").boundingBox();
  if (!panel) throw new Error("確認の表示領域がありません");
  const y = Math.round(panel.y + 50);
  const viewport = page.viewportSize();
  if (!viewport) throw new Error("画面サイズを取得できません");

  await swipe(page, { x: 200, y: y + 115 }, { x: 170, y });
  await expect(selected).toHaveText("取引");
  await swipe(page, { x: viewport.width - 20, y }, { x: viewport.width - 155, y });
  await expect(selected).toHaveText("取引");
  await swipe(page, { x: 225, y }, { x: 70, y });
  await expect(selected).toHaveText("添付");
  await swipe(page, { x: 225, y }, { x: 70, y });
  await expect(selected).toHaveText("一致候補");
  await swipe(page, { x: 80, y }, { x: 225, y });
  await expect(selected).toHaveText("添付");
});
