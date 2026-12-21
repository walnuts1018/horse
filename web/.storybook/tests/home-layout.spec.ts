import { expect, test } from "@playwright/test";

const homeStory = (story: string) =>
  `/iframe.html?id=${encodeURIComponent(`画面-ホーム--${story}`)}&viewMode=story`;

test("長い家計簿名と大きな支出を表示し、主要導線を順に操作できる", async ({ page }) => {
  await page.goto(homeStory("mobile"));
  const heading = page.getByRole("heading", { level: 1, name: /家族みんなで使っている/ });
  const addPurchase = page.getByRole("link", { name: "買い物を追加" });
  const metrics = page.getByRole("region", { name: "今月の家計" });
  const review = metrics.getByRole("link", { name: /確認待ち\s*1,000,000件/ });
  const spending = metrics.getByRole("link", { name: /\d+月の支出.*999,999,999,999/ });
  await expect(spending).toBeVisible();
  const titleBox = (await heading.boundingBox())!;
  const actionBox = (await addPurchase.boundingBox())!;
  expect(actionBox.x).toBeGreaterThanOrEqual(titleBox.x + titleBox.width);
  expect(actionBox.y).toBeLessThan(titleBox.y + titleBox.height);
  expect(actionBox.y + actionBox.height).toBeGreaterThan(titleBox.y);
  expect(actionBox.height).toBeGreaterThanOrEqual(44);
  for (const link of [review, spending]) {
    const clippedText = await link.evaluate((element) => {
      const bounds = element.getBoundingClientRect();
      return Array.from(element.querySelectorAll("span, strong")).flatMap((text) => {
        const range = document.createRange();
        range.selectNodeContents(text);
        const fragments = [...range.getClientRects()];
        const singleLine =
          Math.max(...fragments.map(({ top }) => top)) <
          Math.min(...fragments.map(({ bottom }) => bottom));
        const fits = fragments.every(
          ({ left, right }) => left >= bounds.left && right <= bounds.right,
        );
        return fragments.length &&
          (singleLine || text.classList.contains("home-spending-label")) &&
          fits
          ? []
          : [text.textContent];
      });
    });
    expect(clippedText).toEqual([]);
  }

  await addPurchase.focus();
  await page.keyboard.press("Tab");
  await expect(spending).toBeFocused();
  await expect(spending).toHaveAttribute("href", /\/analysis\?month=/);
  await page.keyboard.press("Tab");
  await expect(review).toBeFocused();
  const recent = page.getByRole("region", { name: "最近の買い物" });
  const noMerchant = recent.getByRole("link", { name: /牛乳/ });
  await expect(noMerchant).toBeVisible();
  await expect(recent.getByRole("heading", { level: 3, name: /\d{4}年2月3日/ })).toBeVisible();
  const ledger = recent.getByRole("link", { name: "帳簿を見る" });
  expect((await ledger.boundingBox())!.height).toBeGreaterThanOrEqual(44);
  await expect(ledger).toHaveAttribute("href", /\/ledger$/);
});

test("買い物が空なら帳簿への補助リンクを表示しない", async ({ page }) => {
  await page.goto(homeStory("first-purchase"));
  const recent = page.getByRole("region", { name: "最近の買い物" });
  await expect(recent.getByText("買い物はまだありません")).toBeVisible();
  await expect(recent.getByRole("link", { name: "帳簿を見る" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "買い物を追加" })).toBeVisible();
});
