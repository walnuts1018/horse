import { expect, test } from "@playwright/test";

test("店舗の別表記を登録し、解除できる", async ({ page }) => {
  const entry = { alias_name: "Ｍ北店", display_name: "スーパー北口" };
  const changes: unknown[] = [];
  await page.route("**/purchases/merchant-aliases/*", async (route) => {
    if (route.request().method() === "GET") {
      await route.fulfill({ json: { aliases: [] } });
      return;
    }
    const change = route.request().postDataJSON();
    changes.push(change);
    await route.fulfill({ json: { aliases: changes.length === 1 ? [entry] : [] } });
  });
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-設定--members") + "&viewMode=story",
  );
  await page.getByRole("tab", { name: "店舗" }).click();
  await page.getByRole("textbox", { name: "別表記" }).fill(entry.alias_name);
  await page.getByRole("textbox", { name: "集計名" }).fill(entry.display_name);
  await page.getByRole("button", { name: "追加", exact: true }).click();
  const aliases = page.getByRole("list", { name: "登録済みの別表記" });
  await expect(aliases).toContainText(entry.display_name);
  await aliases.getByRole("button", { name: entry.alias_name + "の登録を解除" }).click();
  await expect(aliases).toHaveCount(0);
  expect(changes).toEqual([
    { action: "save", ...entry },
    { action: "remove", alias_name: entry.alias_name, expected_display_name: entry.display_name },
  ]);
});
