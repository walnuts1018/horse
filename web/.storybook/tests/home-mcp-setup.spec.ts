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
    await expect(popup.getByText(/ZITADEL/)).toBeVisible();
    await popup.getByRole("button", { name: "コピー" }).click();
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
