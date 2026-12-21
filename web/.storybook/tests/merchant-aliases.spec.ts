import { expect, test } from "@playwright/test";

test("店舗の別表記を登録・編集し、確認して解除できる", async ({ page }) => {
  const entry = { alias_name: "Ｍ北店", display_name: "スーパー北口" };
  const updated = { ...entry, display_name: "北口スーパー" };
  const changes: unknown[] = [];
  let saved: (typeof entry)[] = [];
  await page.route("**/purchases/merchant-aliases/*", async (route) => {
    if (route.request().method() !== "GET") {
      changes.push(route.request().postDataJSON());
      saved = changes.length === 1 ? [entry] : changes.length === 2 ? [updated] : [];
    }
    await route.fulfill({ json: { aliases: saved } });
  });
  await page.goto(
    "/iframe.html?id=" + encodeURIComponent("画面-設定--members") + "&viewMode=story",
  );
  await page.getByRole("tab", { name: "店舗" }).click();
  await page.getByRole("button", { name: "追加", exact: true }).click();
  const create = page.getByRole("dialog", { name: "店舗の別表記を追加" });
  await create.getByRole("textbox", { name: "別表記" }).fill(entry.alias_name);
  await create.getByRole("textbox", { name: "集計名" }).fill(entry.display_name);
  await create.getByRole("button", { name: "追加", exact: true }).click();

  const aliases = page.getByRole("list", { name: "登録済みの別表記" });
  const editAlias = aliases.getByRole("button", { name: entry.alias_name + "の集計名を編集" });
  await expect(aliases).toContainText(entry.display_name);
  await editAlias.click();
  const edit = page.getByRole("dialog", { name: "店舗の別表記を編集" });
  const displayName = edit.getByRole("textbox", { name: "集計名" });
  await expect(displayName).toHaveValue(entry.display_name);
  await expect(edit.getByRole("button", { name: "変更なし" })).toBeDisabled();
  await displayName.fill(updated.display_name);
  await edit.getByRole("button", { name: "保存", exact: true }).click();
  await expect(aliases).toContainText(updated.display_name);

  await editAlias.click();
  const remove = edit.getByRole("button", { name: "登録を解除", exact: true });
  const confirm = page.getByRole("alertdialog", { name: "店舗の別表記を解除しますか？" });
  await remove.click();
  await expect(confirm).toContainText(entry.alias_name);
  await confirm.getByRole("button", { name: "キャンセル", exact: true }).click();
  await expect(edit).toBeVisible();
  expect(changes).toHaveLength(2);

  await remove.click();
  await confirm.getByRole("button", { name: "解除する", exact: true }).click();
  await expect(aliases).toHaveCount(0);
  expect(changes).toEqual([
    { action: "save", ...entry },
    { action: "save", ...updated, expected_display_name: entry.display_name },
    { action: "remove", alias_name: entry.alias_name, expected_display_name: updated.display_name },
  ]);
});

test("店舗別から代表店舗と集計条件を指定した帳簿を開ける", async ({ page }) => {
  await page.route("**/purchases/merchant-spending/*", async (route) => {
    await route.fulfill({
      json: {
        merchants: [
          { name: "スーパー北口", amount_yen: 1000 },
          { name: "", amount_yen: 400 },
        ],
      },
    });
  });
  await page.goto("/iframe.html?id=画面-支出分析--monthly&viewMode=story");
  await page.getByText("店舗別", { exact: true }).click();
  const merchant = page.getByRole("link", { name: /^スーパー北口/ });
  await merchant.focus();
  const filters = async (link: typeof merchant) => {
    const href = await link.getAttribute("href");
    if (!href) throw new Error("帳簿へのリンクがありません");
    return new URL(href, page.url()).searchParams;
  };
  const confirmed = await filters(merchant);
  expect(confirmed.get("merchantFilter")).toBe("スーパー北口");
  expect(confirmed.get("fromMonth")).toBe("2027-01");
  expect(confirmed.get("toMonth")).toBe("2027-01");
  expect(confirmed.get("spendingScope")).toBe("CONFIRMED");
  expect(confirmed.has("search")).toBe(false);
  const unnamed = await filters(page.getByRole("link", { name: /^店舗未入力/ }));
  expect(unnamed.get("merchantFilter")).toBe("");

  await page.getByRole("button", { name: "未確認を含む" }).click();
  await expect(merchant).toHaveAttribute("href", /spendingScope=INCLUDING_PENDING/);
  await page.getByRole("button", { name: "前月" }).click();
  await expect(merchant).toHaveAttribute("href", /fromMonth=2026-12/);
});
