import { expect, test, type Page, type APIRequestContext, type Locator } from "@playwright/test";
import { z } from "zod";

const sessionToken = "horse-e2e-session-token";

function createSignal() {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

async function openHouseholdMenu(page: Page, name: string) {
  const selector = { name, exact: true };
  await expect(page.locator(".sidebar").getByRole("button", selector)).toHaveCount(0);
  await expect(page.locator(".topbar").getByRole("button", selector)).toHaveCount(0);
  await page.locator(".page-content").getByRole("button", selector).click();
}

function navPositions(nav: Locator) {
  return nav.locator("a, button").evaluateAll((controls) =>
    controls.map((control) => {
      const { x, y } = control.getBoundingClientRect();
      return { x, y };
    }),
  );
}

async function seedHousehold(
  page: Page,
  request: APIRequestContext,
  baseURL: string,
  name: string,
) {
  await page.context().addCookies([
    {
      name: "horse_session",
      value: sessionToken,
      url: baseURL,
      httpOnly: true,
      sameSite: "Lax",
    },
  ]);
  const seed = await request.post("/graphql", {
    headers: { origin: baseURL, cookie: `horse_session=${sessionToken}` },
    data: {
      variables: { name },
      query: `mutation SeedHousehold($name: String!) {
        createHousehold(input: { name: $name, memberNames: [] }) {
          ... on CreateHouseholdSuccess { result { id } }
        }
      }`,
    },
  });
  const {
    data: {
      createHousehold: {
        result: { id },
      },
    },
  } = z
    .object({
      data: z.object({ createHousehold: z.object({ result: z.object({ id: z.string() }) }) }),
    })
    .parse(await seed.json());
  return id;
}

test("家計簿が1冊の状態から2冊目を追加し、保存した名前で切り替える", async ({
  page,
  request,
  baseURL,
}) => {
  await page.setViewportSize({ width: 320, height: 760 });
  const suffix = crypto.randomUUID().slice(0, 6);
  const originalName = `元の家計簿 ${suffix}`;
  const createdName = `別の家計簿 ${suffix}`;
  const id = await seedHousehold(page, request, baseURL!, originalName);
  await page.goto(`/households/${id}/settings?tab=catalog`);
  const catalogTab = page.getByRole("tab", { name: "カテゴリ", exact: true });
  await expect(catalogTab).toHaveAttribute("aria-selected", "true", { timeout: 15_000 });
  await page.getByText("カテゴリを追加", { exact: true }).click();
  const category = page.getByPlaceholder("カテゴリ名", { exact: true });
  await expect(category).toBeVisible();

  const dock = page.getByRole("navigation", { name: "主な画面" });
  await expect(dock.getByRole("link")).toHaveText(["ホーム", "確認", "帳簿", "精算"]);
  await expect(dock.locator("[aria-current=page]")).toHaveCount(0);
  const dockPositions = await navPositions(dock);
  const more = dock.getByRole("button", { name: "その他", exact: true });
  const popup = page.getByRole("dialog", { name: "その他", exact: true });
  const openMore = async () => {
    await more.click();
    await expect(popup).toBeVisible();
    await expect(more).toHaveAttribute("aria-expanded", "true");
    const anchor = await more.boundingBox();
    const box = await popup.boundingBox();
    expect(anchor).not.toBeNull();
    expect(box).not.toBeNull();
    if (anchor && box) {
      expect(box.y + box.height).toBeLessThan(anchor.y);
      expect(Math.abs(box.x + box.width - (anchor.x + anchor.width))).toBeLessThanOrEqual(12);
    }
  };
  await expect(page.locator(".desktop-sidebar")).toHaveCount(0);
  await openMore();
  await expect(popup.getByRole("link")).toHaveText(["分析", "設定"]);
  await expect(popup.getByRole("link", { name: "設定" })).toHaveAttribute("aria-current", "page");
  await expect(popup.getByRole("button", { name: "ログアウト" })).toBeVisible();
  await more.click();
  await expect(popup).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 760 });
  await openMore();
  await page.keyboard.press("Escape");
  await expect(popup).toHaveCount(0);
  await expect(more).toBeFocused();
  await openMore();
  await page.locator(".topbar").click();
  await expect(popup).toHaveCount(0);
  await openMore();
  await page.setViewportSize({ width: 1280, height: 760 });
  await expect(page.locator(".desktop-sidebar")).toBeVisible();
  await expect(popup).toHaveCount(0);
  await page.setViewportSize({ width: 320, height: 760 });
  await expect(dock).toBeVisible();
  await expect(more).toHaveAttribute("aria-expanded", "false");
  const membersTab = page.getByRole("tab", { name: "メンバー", exact: true });
  await expect(membersTab).toBeInViewport({ ratio: 1 });

  await category.fill("未保存のカテゴリ");
  await openHouseholdMenu(page, originalName);
  const menu = page.getByRole("menu");
  const add = menu.getByRole("menuitem", { name: "家計簿を追加", exact: true });
  await add.click();
  const dialog = page.getByRole("dialog", { name: "家計簿を追加" });
  const name = dialog.getByLabel("家計簿名");
  await expect(name).toBeFocused();
  await name.fill("破棄する名前");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("button", { name: originalName, exact: true })).toBeFocused();
  await openHouseholdMenu(page, originalName);
  await add.click();
  await expect(name).toHaveValue("");
  const create = dialog.getByRole("button", { name: "作成する" });
  await name.fill("家".repeat(41));
  await expect(create).toBeDisabled();
  await expect(dialog.getByText("家計簿名が長すぎます")).toBeVisible();
  await name.fill(`  ${createdName}  `);
  await create.click();
  const discard = page.getByRole("alertdialog", { name: /未保存の変更/ });
  await discard.getByRole("button", { name: "キャンセル" }).click();
  await expect(create).toBeEnabled();
  await expect(page).toHaveURL(new RegExp(`/households/${id}/settings`));
  await expect(category).toHaveValue("未保存のカテゴリ");

  const delayed = createSignal();
  const createRequested = createSignal();
  let createRequests = 0;
  await page.route("**/graphql", async (route) => {
    const intercepted = route.request();
    if (
      intercepted.method() === "POST" &&
      String(intercepted.postDataJSON()?.query).includes("mutation CreateHouseholdMutation")
    ) {
      createRequests++;
      createRequested.resolve();
      await delayed.promise;
    }
    await route.continue();
  });
  const saved = page.waitForResponse(
    (response) =>
      response.url().endsWith("/graphql") &&
      String(response.request().postDataJSON()?.query).includes("mutation CreateHouseholdMutation"),
  );
  await create.click();
  await discard.getByRole("button", { name: "作成する" }).click();
  await createRequested.promise;
  await expect(dialog.getByRole("button", { name: "閉じる" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("button", { name: "作成中…" })).toBeDisabled();
  delayed.resolve();
  expect((await (await saved).json()).data.createHousehold.result.name).toBe(createdName);
  expect(createRequests).toBe(1);
  await expect(page.getByRole("heading", { name: createdName })).toBeVisible();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator("#main-content")).toBeFocused();
  await expect(page.getByRole("button", { name: createdName, exact: true })).toHaveCount(0);
  await more.click();
  await popup.getByRole("link", { name: "設定", exact: true }).click();
  await expect(popup).toHaveCount(0);
  await openHouseholdMenu(page, createdName);
  await menu.getByRole("menuitem", { name: originalName, exact: true }).click();
  await expect(page.getByRole("button", { name: originalName, exact: true })).toBeVisible();
  await dock.getByRole("link", { name: "ホーム", exact: true }).click();
  await expect(page.getByRole("heading", { name: originalName })).toBeVisible();
  await expect.poll(() => navPositions(dock)).toEqual(dockPositions);
  const width = page.viewportSize()?.width ?? 1280;
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    width,
  );
});

test("設定で変更した家計簿名がメニューとホームに反映される", async ({ page, request, baseURL }) => {
  const suffix = crypto.randomUUID().slice(0, 6);
  const originalName = `変更前の家計簿 ${suffix}`;
  const updatedName = `変更後の家計簿 ${suffix}`;
  const id = await seedHousehold(page, request, baseURL!, originalName);
  await page.goto(`/households/${id}`);
  await expect(page.getByRole("heading", { name: originalName })).toBeVisible();
  const nav = page.getByRole("navigation", { name: "メニュー", exact: true });
  const expectedLinks = ["ホーム", "確認", "帳簿", "精算", "分析", "設定"];
  await expect(nav.getByRole("link")).toHaveText(expectedLinks);
  const homePositions = await navPositions(nav);
  await nav.getByRole("link", { name: "設定", exact: true }).click();
  const rename = page.getByRole("button", { name: "家計簿名を変更", exact: true });
  const editor = page.getByRole("dialog", { name: "家計簿名を変更", exact: true });
  const input = editor.getByRole("textbox", { name: "家計簿名", exact: true });
  const save = editor.getByRole("button", { name: "保存", exact: true });
  await expect(page.getByRole("textbox", { name: "家計簿名", exact: true })).toHaveCount(0);
  await expect.poll(() => navPositions(nav)).toEqual(homePositions);
  await rename.click();
  await expect(input).toHaveValue(originalName);
  await expect(input).toBeFocused();
  await expect(save).toBeDisabled();
  await input.fill("家".repeat(41));
  await expect(save).toBeDisabled();
  await expect(editor.getByText("家計簿名が長すぎます")).toBeVisible();
  await editor.getByRole("button", { name: "キャンセル", exact: true }).click();
  await expect(rename).toBeFocused();
  await rename.click();
  await expect(input).toHaveValue(originalName);
  await input.fill("保存しない名前");
  await page.keyboard.press("Escape");
  await expect(rename).toBeFocused();
  await rename.click();
  await expect(input).toHaveValue(originalName);
  await input.fill(`  ${updatedName}  `);
  const saved = page.waitForResponse(
    (response) =>
      response.url().endsWith("/graphql") &&
      String(response.request().postDataJSON()?.query).includes("mutation RenameHouseholdMutation"),
  );
  await save.click();
  expect((await (await saved).json()).data.renameHousehold.name).toBe(updatedName);
  await expect(editor).toHaveCount(0);
  await expect(rename).toBeFocused();
  await openHouseholdMenu(page, updatedName);
  await expect(page.getByRole("menu").getByRole("menuitem", { name: updatedName })).toBeVisible();
  await page.keyboard.press("Escape");
  await page
    .getByRole("navigation", { name: "メニュー", exact: true })
    .getByRole("link", { name: "ホーム" })
    .click();
  await expect(page.getByRole("heading", { name: updatedName })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: updatedName })).toBeVisible();
});

test("開けない家計簿リンクから別の家計簿に無断で移動しない", async ({ page, request, baseURL }) => {
  const name = `リンク確認 ${crypto.randomUUID().slice(0, 6)}`;
  const id = await seedHousehold(page, request, baseURL!, name);
  const unavailable = `/households/${crypto.randomUUID()}/ledger`;
  await page.goto(unavailable);
  await expect(page.getByRole("heading", { name: "家計簿を開けません" })).toBeVisible();
  await expect(page).toHaveURL(new RegExp(`${unavailable}$`));
  await page.getByRole("button", { name, exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/households/${id}/ledger$`));
  await expect(page.getByRole("heading", { name: "帳簿" })).toBeVisible();
});

test("同じブラウザで開き直すと最後の家計簿に戻り、招待を先に確認できる", async ({
  page,
  request,
  baseURL,
}) => {
  const suffix = crypto.randomUUID().slice(0, 6);
  const names = [`家計簿A ${suffix}`, `家計簿B ${suffix}`] as const;
  const ids = [
    await seedHousehold(page, request, baseURL!, names[0]),
    await seedHousehold(page, request, baseURL!, names[1]),
  ] as const;
  const result = await request.post("/graphql", {
    headers: { origin: baseURL!, cookie: `horse_session=${sessionToken}` },
    data: { query: "{ households { id } }" },
  });
  const {
    data: { households },
  } = z
    .object({ data: z.object({ households: z.array(z.object({ id: z.string() })) }) })
    .parse(await result.json());
  const chosen = households[0]?.id === ids[0] ? 1 : 0;
  const previous = chosen === 0 ? 1 : 0;
  await page.goto(`/households/${ids[previous]}`);
  await expect(page.getByRole("heading", { name: names[previous], exact: true })).toBeVisible();
  await page.goto(`/households/${ids[chosen]}`);
  await expect(page.getByRole("heading", { name: names[chosen], exact: true })).toBeVisible();

  const context = page.context();
  await page.close();
  const reopened = await context.newPage();
  await reopened.goto("/");
  await expect(reopened).toHaveURL(`/households/${ids[chosen]}`);
  await expect(reopened.getByRole("heading", { name: names[chosen], exact: true })).toBeVisible();

  await reopened.goto("/#invite=fixture-pending-invitation");
  const invitation = reopened.getByRole("region", { name: "家計簿への招待" });
  await expect(invitation).toBeVisible();
  await expect(reopened).toHaveURL("/");
  await invitation.getByRole("button", { name: "閉じる" }).click();
  await expect(reopened).toHaveURL(`/households/${ids[chosen]}`);
});

test("招待への参加中は閉じたり二重送信したりできない", async ({ page, request, baseURL }) => {
  const suffix = crypto.randomUUID().slice(0, 6);
  const originalName = `参加前 ${suffix}`;
  const joinedName = `参加先 ${suffix}`;
  const original = await seedHousehold(page, request, baseURL!, originalName);
  const joined = await seedHousehold(page, request, baseURL!, joinedName);
  const started = createSignal();
  const release = createSignal();
  let requests = 0;
  await page.route("**/graphql", async (route) => {
    if (
      !String(route.request().postDataJSON()?.query).includes(
        "mutation AcceptHouseholdInvitationMutation",
      )
    ) {
      return route.continue();
    }
    requests++;
    if (requests === 1) {
      started.resolve();
      await release.promise;
      return route.fulfill({
        json: {
          data: {
            acceptHouseholdInvitation: {
              __typename: "AcceptHouseholdInvitationUserError",
              __isMutationError: "AcceptHouseholdInvitationUserError",
              code: "CONFLICT",
              message: "招待を受け入れられませんでした。",
            },
          },
        },
      });
    }
    return route.fulfill({
      json: {
        data: {
          acceptHouseholdInvitation: {
            __typename: "AcceptHouseholdInvitationSuccess",
            result: { id: joined, name: joinedName },
          },
        },
      },
    });
  });

  await page.goto(`/households/${original}#invite=fixture-pending-invitation`);
  const invitation = page.getByRole("region", { name: "家計簿への招待" });
  const close = invitation.getByRole("button", { name: "閉じる" });
  const accept = invitation.getByRole("button", { name: /^(参加する|参加中…)$/ });
  await accept.focus();
  await page.keyboard.press("Enter");
  await started.promise;
  try {
    await expect(close).toBeDisabled();
    await expect(accept).toBeDisabled();
    await expect(accept).toBeFocused();
    await expect(accept).toHaveAccessibleName("参加中…");
    await page.keyboard.press("Enter");
    await expect(invitation).toBeVisible();
    await expect(page).toHaveURL(`/households/${original}`);
  } finally {
    release.resolve();
  }
  await expect(accept).toHaveAccessibleName("参加する");
  await expect(close).toBeEnabled();
  await expect(accept).toBeEnabled();
  await expect(page.getByText("招待を受け入れられませんでした。", { exact: true })).toBeVisible();
  expect(requests).toBe(1);

  await accept.click();
  await expect(page).toHaveURL(`/households/${joined}`);
  await expect(page.getByRole("heading", { name: joinedName, exact: true })).toBeVisible();
  await expect(invitation).toHaveCount(0);
  expect(requests).toBe(2);
});

test("セッション取得が一時的に失敗したときは再ログインを要求しない", async ({
  page,
  request,
  baseURL,
}) => {
  const name = `再試行 ${crypto.randomUUID().slice(0, 6)}`;
  const id = await seedHousehold(page, request, baseURL!, name);
  // StrictModeでは初回のEffectを再実行するため、エラー画面を確認するまで障害を維持する。
  const failedSession = page.waitForResponse(
    (response) => response.url().endsWith("/auth/me") && response.status() === 503,
  );
  await page.route("**/auth/me", (route) => route.fulfill({ status: 503 }));
  await page.goto(`/households/${id}`);
  await failedSession;
  await expect(page.getByRole("heading", { name: "家計簿を読み込めませんでした" })).toBeVisible();
  await expect(page.getByRole("link", { name: "ログイン" })).toHaveCount(0);

  await page.unroute("**/auth/me");
  const recoveredSession = page.waitForResponse(
    (response) => response.url().endsWith("/auth/me") && response.ok(),
  );
  await page.getByRole("button", { name: "再試行" }).click();
  await recoveredSession;
  await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
  await expect(page).toHaveURL(`/households/${id}`);
});

test("旧分析と証憑のリンクから期間や証憑条件を失わず移動する", async ({
  page,
  request,
  baseURL,
}) => {
  const id = await seedHousehold(page, request, baseURL!, "旧リンクの移行");
  await page.goto(
    `/households/${id}/analysis?dimension=item&period=1&month=2026-11&search=%E6%B2%B3%E5%86%85`,
  );
  await expect.poll(() => new URL(page.url()).pathname).toBe(`/households/${id}/ledger`);
  const ledger = new URL(page.url()).searchParams;
  expect(ledger.get("viewMode")).toBe("items");
  expect(ledger.get("fromMonth")).toBe("2026-11");
  expect(ledger.get("toMonth")).toBe("2026-11");
  expect(ledger.get("search")).toBe("河内");

  await page.goto(`/households/${id}/imports?store=invoice&sourceKind=RECEIPT`);
  await expect.poll(() => new URL(page.url()).pathname).toBe(`/households/${id}/review`);
  const review = new URL(page.url()).searchParams;
  expect(review.get("tab")).toBe("documents");
  expect(review.get("sourceKind")).toBe("RECEIPT");
  expect(review.get("store")).toBe("invoice");

  const reviewTabs = page.getByRole("navigation", { name: "確認の種類" });
  const currentTab = reviewTabs.locator('[aria-current="page"]');
  await expect(currentTab).toHaveText("添付");
  const purchasesTab = reviewTabs.getByRole("link", { name: "取引", exact: true });
  await purchasesTab.focus();
  await page.keyboard.press("Enter");
  await expect(currentTab).toHaveText("取引");
  await page.goBack();
  await expect(currentTab).toHaveText("添付");
  await expect(page).toHaveURL((url) => url.searchParams.get("store") === "invoice");
});

test("設定から家計簿を書き出し、分析から指定期間の集計を書き出せる", async ({
  page,
  request,
  baseURL,
}) => {
  const name = `書き出し ${crypto.randomUUID().slice(0, 6)}`;
  const id = await seedHousehold(page, request, baseURL!, name);
  await page.goto(`/households/${id}/settings?tab=data`);
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "JSONを書き出す" }).click();
  expect((await download).suggestedFilename()).toBe("horse.json");
  const exported = await request.get(`/exports/households/${id}?format=json`, {
    headers: { cookie: `horse_session=${sessionToken}` },
  });
  expect(exported.ok()).toBeTruthy();
  expect(exported.headers()["cache-control"]).toContain("no-store");
  expect((await exported.json()).datasets.households[0].name).toBe(name);
  const csv = page.waitForEvent("download");
  await page.getByRole("link", { name: "CSVを書き出す" }).click();
  expect((await csv).suggestedFilename()).toBe("horse.csv");

  await page.goto(`/households/${id}/analysis?month=2026-11`);
  await page.getByRole("button", { name: "集計を書き出す" }).click();
  const audit = page.getByRole("dialog", { name: "集計を書き出す" });
  await expect(audit.getByLabel("開始日")).toHaveValue("2026-11-01");
  await expect(audit.getByLabel("終了日")).toHaveValue("2026-11-30");
  await audit.getByLabel("開始日").fill("2026-10-15");
  await audit.getByLabel("未確認の会計を含む").check();
  const auditDownload = page.waitForEvent("download");
  const auditResponse = page.waitForResponse((response) =>
    new URL(response.url()).pathname.startsWith("/exports/purchase-audit/"),
  );
  await audit.getByRole("button", { name: "JSONを書き出す" }).click();
  expect((await auditDownload).suggestedFilename()).toContain("2026-10-15_2026-11-30.json");
  const report = await auditResponse;
  expect(report.headers()["cache-control"]).toBe("no-store");
  expect(await report.json()).toMatchObject({
    from: "2026-10-15",
    through: "2026-11-30",
    include_pending: true,
    totals: { amount_yen: 0, purchase_count: 0, item_count: 0, adjustment_yen: 0 },
  });
});

test("有効期間の変更は新しく発行する招待にだけ適用される", async ({ page, request, baseURL }) => {
  const id = await seedHousehold(page, request, baseURL!, "招待の家計簿");
  await page.clock.install();
  await page.goto(`/households/${id}/settings?tab=members`);

  const form = page.getByRole("form", { name: "新しい招待リンク" });
  const expiry = form.getByRole("combobox", { name: "有効期間" });
  const issue = form.getByRole("button", { name: "招待リンクを発行" });
  const issued = page.getByRole("region", { name: "使える招待リンク" });
  const rows = issued.getByRole("listitem");
  const create = page.getByRole("button", { name: "新規発行" });
  await expect(expiry).toHaveCount(0);
  await create.click();
  await expiry.selectOption("1");
  await issue.click();

  await expect(rows).toHaveCount(1);
  const previousExpiry = await rows.first().locator("time").getAttribute("datetime");
  expect(previousExpiry).not.toBeNull();
  const issuedLink = await rows.first().getByRole("textbox", { name: "招待リンク" }).inputValue();
  await page.getByRole("tab", { name: "カテゴリ", exact: true }).click();
  await page.getByRole("tab", { name: "メンバー", exact: true }).click();
  await expect(rows.first().getByRole("textbox", { name: "招待リンク" })).toHaveValue(issuedLink);
  await expect(rows.first().locator("time")).toHaveAttribute("datetime", previousExpiry!);

  await create.click();
  await expiry.selectOption("30");
  const backgroundLinks = page.getByRole("region", {
    name: "使える招待リンク",
    includeHidden: true,
  });
  await expect(backgroundLinks.locator("time")).toHaveAttribute("datetime", previousExpiry!);
  await issue.click();
  await expect(rows).toHaveCount(2);

  const old = rows.filter({ has: page.locator(`time[datetime="${previousExpiry}"]`) });
  const newest = rows.filter({ has: page.getByRole("button", { name: "リンクをコピー" }) });
  await expect(old).toHaveCount(1);
  await expect(old.getByRole("button", { name: "リンクをコピー" })).toHaveCount(0);
  await expect(newest.getByRole("textbox", { name: "招待リンク" })).toHaveAttribute("readonly", "");
  const newExpiry = await newest.locator("time").getAttribute("datetime");
  expect(Date.parse(newExpiry!) - Date.parse(previousExpiry!)).toBeGreaterThan(28 * 86_400_000);

  await old.getByRole("button", { name: "無効にする", exact: true }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "無効にする" }).click();
  await expect(old).toHaveCount(0);
  await page.getByText("招待の履歴", { exact: true }).click();
  const history = page.locator("details").filter({ hasText: "招待の履歴" });
  await expect(history.getByText("無効", { exact: true })).toBeVisible();
  await expect(newest.getByRole("button", { name: "リンクをコピー" })).toBeVisible();

  await page.clock.fastForward(31 * 86_400_000);
  await expect(issued).toHaveCount(0);
  await expect(history.getByText("期限切れ", { exact: true })).toBeVisible();
});
