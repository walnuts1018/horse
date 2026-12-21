import { expect, test } from "@playwright/test";

for (const story of ["overview", "first-purchase"]) {
  test(`ホーム(${story})でMCP URLを確認し、キーボードで閉じられる`, async ({ page }) => {
    await page.addInitScript(() => {
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value: {
          writeText(text: string) {
            return text === new URL("/mcp", window.location.origin).href
              ? Promise.resolve()
              : Promise.reject(new Error("Unexpected MCP URL"));
          },
        },
      });
    });
    const origin = () => new URL(page.url()).origin;
    let requests = 0;
    await page.route("**/.well-known/oauth-protected-resource/mcp", async (route) => {
      requests += 1;
      await route.fulfill({ json: { resource: `${origin()}/mcp` } });
    });
    await page.goto(
      `/iframe.html?id=${encodeURIComponent(`画面-ホーム--${story}`)}&viewMode=story`,
    );
    const trigger = page.getByRole("button", { name: "AIアプリと連携" });
    await expect(trigger).toBeVisible();
    expect(requests).toBe(0);
    await trigger.click();
    const popup = page.getByRole("dialog", { name: "AIアプリと連携" });
    const url = popup.getByRole("textbox", { name: "MCP URL" });
    await expect(url).toHaveValue(`${origin()}/mcp`);
    await expect(url).not.toBeEditable();
    await expect(popup).toHaveAccessibleDescription(/ログインして連携を許可/);
    await popup.getByRole("button", { name: "MCP URLをコピー" }).click();
    await expect(popup.getByRole("status")).toHaveText("コピーしました");
    await page.keyboard.press("Escape");
    await expect(popup).toBeHidden();
    await expect(trigger).toBeFocused();
  });
}

test("異なる公開元を指すMCP URLは案内しない", async ({ page }) => {
  await page.route("**/.well-known/oauth-protected-resource/mcp", async (route) => {
    await route.fulfill({ json: { resource: "https://another-site.invalid/mcp" } });
  });
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-ホーム--first-purchase")}&viewMode=story`,
  );
  await page.getByRole("button", { name: "AIアプリと連携" }).click();
  const popup = page.getByRole("dialog", { name: "AIアプリと連携" });
  await expect(popup.getByRole("status")).toHaveText("MCP URLを取得できませんでした");
  await expect(popup.getByRole("textbox")).toHaveCount(0);
});

test("接続先の取得とコピーが失敗したとき、その場で復帰できる", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: () => Promise.reject(new Error("Clipboard unavailable")) },
    });
  });
  let metadataAvailable = false;
  await page.route("**/.well-known/oauth-protected-resource/mcp", (route) => {
    if (!metadataAvailable) return route.fulfill({ status: 503 });
    return route.fulfill({ json: { resource: new URL("/mcp", page.url()).href } });
  });
  await page.goto(
    `/iframe.html?id=${encodeURIComponent("画面-ホーム--first-purchase")}&viewMode=story`,
  );
  await page.getByRole("button", { name: "AIアプリと連携" }).click();
  const popup = page.getByRole("dialog", { name: "AIアプリと連携" });
  await expect(popup.getByRole("status")).toHaveText("MCP URLを取得できませんでした");
  metadataAvailable = true;
  await popup.getByRole("button", { name: "再試行" }).press("Enter");
  const url = popup.getByRole("textbox", { name: "MCP URL" });
  await expect(url).toBeFocused();
  const readLayoutHeight = () => popup.evaluate((element) => getComputedStyle(element).height);
  const heightBefore = await readLayoutHeight();
  await popup.getByRole("button", { name: "MCP URLをコピー" }).click();
  await expect(url).toBeFocused();
  const selection = await url.evaluate((element) => {
    if (!(element instanceof HTMLInputElement)) throw new Error("Expected URL input");
    return [element.selectionStart, element.selectionEnd, element.value.length];
  });
  const length = (await url.inputValue()).length;
  expect(selection).toEqual([0, length, length]);
  await expect(popup.getByRole("status")).toHaveText("選択したURLをコピーしてください");
  expect(await readLayoutHeight()).toBe(heightBefore);
});
