import { expect, test, type Route, type APIRequestContext, type Page } from "@playwright/test";
import { z } from "zod";

const sessionToken = "horse-e2e-session-token";
const graphqlEnvelopeSchema = z.object({
  data: z.unknown().optional(),
  errors: z.array(z.object({ message: z.string() })).optional(),
});

async function graphql<T>(
  request: APIRequestContext,
  query: string,
  dataSchema: z.ZodType<T>,
  variables: Record<string, unknown> = {},
  token = sessionToken,
) {
  const response = await request.post("/graphql", {
    headers: {
      origin: "http://127.0.0.1:3000",
      cookie: `horse_session=${token}`,
    },
    data: { query, variables },
  });
  expect(response.ok()).toBeTruthy();
  const payload = graphqlEnvelopeSchema.parse(await response.json());
  expect(payload.errors).toBeUndefined();
  return dataSchema.parse(payload.data);
}

async function createAuthenticatedHousehold(
  page: Page,
  request: APIRequestContext,
  baseURL: string,
  name: string,
  withPartner = false,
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
  const householdData = await graphql(
    request,
    `
      mutation ($input: CreateHouseholdInput!) {
        createHousehold(input: $input) {
          __typename
          ... on CreateHouseholdSuccess {
            result {
              id
            }
          }
          ... on MutationError {
            message
          }
        }
      }
    `,
    z.object({
      createHousehold: z.object({
        __typename: z.string(),
        result: z.object({ id: z.string() }).optional(),
        message: z.string().optional(),
      }),
    }),
    { input: { name, memberNames: [] } },
  );
  const householdId = householdData.createHousehold.result?.id;
  expect(householdId).toBeTruthy();
  if (withPartner) {
    const invitation = await graphql(
      request,
      `
        mutation ($input: CreateHouseholdInvitationInput!) {
          createHouseholdInvitation(input: $input) {
            ... on CreateHouseholdInvitationSuccess {
              result {
                token
              }
            }
          }
        }
      `,
      z.object({
        createHouseholdInvitation: z.object({ result: z.object({ token: z.string() }) }),
      }),
      { input: { householdId, expiresAt: new Date(Date.now() + 3_600_000).toISOString() } },
    );
    await graphql(
      request,
      `
        mutation ($input: AcceptHouseholdInvitationInput!) {
          acceptHouseholdInvitation(input: $input) {
            __typename
          }
        }
      `,
      z.object({
        acceptHouseholdInvitation: z.object({
          __typename: z.literal("AcceptHouseholdInvitationSuccess"),
        }),
      }),
      { input: { token: invitation.createHouseholdInvitation.result.token } },
      "horse-e2e-partner-session-token",
    );
  }
  return householdId!;
}

function postPurchase(request: APIRequestContext, input: Record<string, unknown>) {
  return graphql(
    request,
    `
      mutation ($input: CreatePurchaseInput!) {
        createAndPostPurchase(input: $input) {
          __typename
          ... on CreateAndPostPurchaseSuccess {
            result {
              id
              status
            }
          }
        }
      }
    `,
    z.object({
      createAndPostPurchase: z.object({
        __typename: z.literal("CreateAndPostPurchaseSuccess"),
        result: z.object({ id: z.string(), status: z.literal("POSTED") }),
      }),
    }),
    { input },
  );
}

test("旧形式の買い物を帳簿で編集し、再読み込み後も表示する", async ({ page, request, baseURL }) => {
  test.setTimeout(45_000);
  const pageErrors: Error[] = [];
  const failedGraphqlRequests: Array<{ operation: string; error: string }> = [];
  page.on("pageerror", (error) => pageErrors.push(error));
  page.on("requestfailed", (failedRequest) => {
    if (!failedRequest.url().endsWith("/graphql")) return;
    const query = String(failedRequest.postDataJSON()?.query ?? "");
    const [, kind, operation = "anonymous"] =
      /^\s*(query|mutation|subscription)\s+(\w+)/.exec(query) ?? [];
    const error = failedRequest.failure()?.errorText ?? "unknown";
    if (error === "net::ERR_ABORTED" && (kind === "query" || kind === "subscription")) return;
    failedGraphqlRequests.push({ operation, error });
  });
  const schema = await graphql(
    request,
    "{ __schema { queryType { name } types { name fields { name } } } }",
    z.object({
      __schema: z.object({
        queryType: z.object({ name: z.string() }),
        types: z.array(
          z.object({
            name: z.string(),
            fields: z
              .array(z.object({ name: z.string() }))
              .nullable()
              .optional(),
          }),
        ),
      }),
    }),
  );
  expect(schema.__schema.queryType.name).toBe("Query");
  expect(
    schema.__schema.types
      .find((type) => type.name === "EffectiveUnitPrice")
      ?.fields?.map((field) => field.name),
  ).toContain("denominatorYen");

  const householdId = await createAuthenticatedHousehold(page, request, baseURL!, "E2E家計", true);
  const inviteResult = await graphql(
    request,
    `
      mutation CreateInvitation($input: CreateHouseholdInvitationInput!) {
        createHouseholdInvitation(input: $input) {
          ... on CreateHouseholdInvitationSuccess {
            result {
              invitation {
                id
                expiresAt
              }
            }
          }
        }
      }
    `,
    z.object({
      createHouseholdInvitation: z.object({
        result: z.object({ invitation: z.object({ id: z.string(), expiresAt: z.string() }) }),
      }),
    }),
    { input: { householdId, expiresAt: new Date(Date.now() + 3_600_000).toISOString() } },
  );
  const invitation = inviteResult.createHouseholdInvitation.result.invitation;
  const { nodes } = await graphql(
    request,
    `
      query InvitationNodes($ids: [ID!]!) {
        nodes(ids: $ids) {
          __typename
          id
          ... on PendingHouseholdInvitation {
            expiresAt
          }
        }
      }
    `,
    z.object({
      nodes: z.array(
        z.object({
          __typename: z.literal("PendingHouseholdInvitation"),
          id: z.string(),
          expiresAt: z.string(),
        }),
      ),
    }),
    { ids: [invitation.id] },
  );
  expect(nodes).toEqual([{ __typename: "PendingHouseholdInvitation", ...invitation }]);
  const viewer = await graphql(
    request,
    "query { viewer { households { id } } }",
    z.object({ viewer: z.object({ households: z.array(z.object({ id: z.string() })) }) }),
  );
  expect(viewer.viewer.households.map((household) => household.id)).toContain(householdId);
  const poolData = await graphql(
    request,
    `
      mutation CreatePool($input: CreatePoolInput!) {
        createPool(input: $input) {
          __typename
          ... on CreatePoolSuccess {
            result {
              id
              fundingRuleVersion
            }
          }
        }
      }
    `,
    z.object({
      createPool: z.object({
        __typename: z.string(),
        result: z.object({ id: z.string(), fundingRuleVersion: z.number() }).optional(),
      }),
    }),
    { input: { householdId, name: "E2E共有", kind: "SHARED" } },
  );
  const poolId = poolData.createPool.result?.id;
  expect(poolId).toBeTruthy();
  const household = await graphql(
    request,
    `query { household(id: "${householdId}") { members { id displayName } } }`,
    z.object({
      household: z.object({
        members: z.array(z.object({ id: z.string(), displayName: z.string() })),
      }),
    }),
  );
  const actorMemberId = household.household.members.find(
    (member) => member.displayName === "E2E Tester",
  )?.id;
  expect(actorMemberId).toBeTruthy();
  const fundingRule = await graphql(
    request,
    `
      mutation SetPoolFundingRule($input: SetPoolFundingRuleInput!) {
        setPoolFundingRule(input: $input) {
          __typename
          ... on SetPoolFundingRuleUserError {
            message
          }
        }
      }
    `,
    z.object({
      setPoolFundingRule: z.object({ __typename: z.string(), message: z.string().optional() }),
    }),
    {
      input: {
        householdId,
        poolId,
        expectedVersion: poolData.createPool.result!.fundingRuleVersion,
        configuration: {
          shared: {
            fundingShares: [{ memberId: actorMemberId, weight: 1 }],
            settlementPolicy: "BALANCE_TO_STANDARD",
          },
        },
      },
    },
  );
  expect(fundingRule.setPoolFundingRule.__typename).toBe("SetPoolFundingRuleSuccess");
  const allocationData = await graphql(
    request,
    `
      mutation SetDefaultAllocation($input: SetDefaultAllocationInput!) {
        setDefaultAllocation(input: $input) {
          __typename
        }
      }
    `,
    z.object({ setDefaultAllocation: z.object({ __typename: z.string() }) }),
    { input: { householdId, allocations: [{ poolId, weight: 1 }] } },
  );
  expect(allocationData.setDefaultAllocation.__typename).toBe("SetDefaultAllocationSuccess");
  const configuredDefaults = await graphql(
    request,
    `query { household(id: "${householdId}") { defaultAllocation { poolId weight } } }`,
    z.object({
      household: z.object({
        defaultAllocation: z.array(z.object({ poolId: z.string(), weight: z.number() })),
      }),
    }),
  );
  expect(configuredDefaults.household.defaultAllocation).toEqual([{ poolId, weight: 1 }]);
  const { createAccount } = await graphql(
    request,
    `
      mutation ($input: CreateAccountInput!) {
        createAccount(input: $input) {
          ... on CreateAccountSuccess {
            result {
              id
            }
          }
        }
      }
    `,
    z.object({ createAccount: z.object({ result: z.object({ id: z.string() }) }) }),
    { input: { householdId, poolId, name: "E2E銀行", kind: "BANK" } },
  );
  const occurredAt = new Date();
  occurredAt.setUTCMilliseconds(0);
  const { createAndPostPurchase } = await postPurchase(request, {
    householdId,
    idempotencyKey: crypto.randomUUID(),
    occurredAt: occurredAt.toISOString(),
    merchant: "E2Eスーパー",
    paymentAllocations: [{ paymentAccountId: createAccount.result.id, amountYen: 436 }],
    items: [
      { name: "りんご", amountYen: 198 },
      { name: "牛乳", amountYen: 238 },
    ],
  });
  await page.goto(`/households/${householdId}/ledger`);
  await expect(page.getByRole("heading", { name: "帳簿" })).toBeVisible();
  await page.reload();
  await expect(page.getByText("E2Eスーパー").first()).toBeVisible();
  await page.goto(`/households/${householdId}/new`);
  await expect(page.getByRole("combobox", { name: "店名" })).toHaveValue("");
  await page.goto(`/households/${householdId}/ledger`);
  await page.getByRole("button", { name: /E2Eスーパー/ }).click();
  await page.getByRole("button", { name: "買い物を編集" }).click();
  const purchaseDate = page.getByLabel("購入日", { exact: true });
  const originalDate = await purchaseDate.inputValue();
  const purchaseTime = page.getByLabel("購入時刻（任意）", { exact: true });
  await expect(purchaseTime).toHaveValue(/^[0-9]{2}:[0-9]{2}/);
  await purchaseDate.fill("");
  await page.getByRole("button", { name: "買い物を保存" }).click();
  await expect(purchaseDate).toBeFocused();
  await expect(purchaseDate).toHaveValue("");
  await purchaseDate.fill(originalDate);
  const editedItem = page.getByLabel("品名", { exact: true }).first();
  await editedItem.fill("青りんご");
  await editedItem.press("Enter");
  await expect(page.getByText("保存済み", { exact: true })).toBeVisible();
  await page.reload();
  const { node: savedPurchase } = await graphql(
    request,
    `
      query SavedPurchaseDate($id: ID!) {
        node(id: $id) {
          ... on Purchase {
            occurredAt
          }
        }
      }
    `,
    z.object({ node: z.object({ occurredAt: z.string() }) }),
    { id: createAndPostPurchase.result.id },
  );
  expect(new Date(savedPurchase.occurredAt).toISOString()).toBe(occurredAt.toISOString());
  const filtersButton = page.getByRole("button", { name: "絞り込み", exact: true });
  await expect(page.getByLabel("開始月")).toBeHidden();
  await filtersButton.click();
  const filtersDialog = page.getByRole("dialog", { name: "絞り込み" });
  await expect(filtersDialog).toBeVisible();
  const thisMonth = filtersDialog.getByRole("button", { name: "今月", exact: true });
  await thisMonth.click();
  await expect(thisMonth).toHaveAttribute("aria-pressed", "true");
  await filtersDialog.getByRole("button", { name: "適用", exact: true }).click();
  await expect(filtersDialog).toBeHidden();
  await page.getByRole("button", { name: /^期間: .*を解除$/ }).click();
  await page.getByRole("button", { name: "品目", exact: true }).click();
  await expect(page.getByText("青りんご", { exact: true })).toBeVisible();
  await expect(page.getByText("牛乳").first()).toBeVisible();
  const ledgerType = await graphql(
    request,
    `
      query {
        ledger: __type(name: "LedgerEntry") {
          possibleTypes {
            kind
            name
          }
        }
      }
    `,
    z.object({
      ledger: z.object({
        possibleTypes: z.array(z.object({ kind: z.string(), name: z.string() })),
      }),
    }),
  );
  expect(ledgerType.ledger.possibleTypes.filter((type) => type.kind !== "OBJECT")).toEqual([]);
  expect(ledgerType.ledger.possibleTypes.map((type) => type.name)).toEqual(
    expect.arrayContaining([
      "AdvanceTransferLedgerEntry",
      "LoanTransferLedgerEntry",
      "RepaymentTransferLedgerEntry",
      "GiftTransferLedgerEntry",
    ]),
  );
  expect(pageErrors).toEqual([]);
  expect(failedGraphqlRequests).toEqual([]);
});

test("ホームの月支出から分析へ移り、カテゴリ別の帳簿を開く", async ({ page, request, baseURL }) => {
  const householdId = await createAuthenticatedHousehold(page, request, baseURL!, "月支出の家計簿");
  const occurredAt = new Date();
  const monthParts = new Intl.DateTimeFormat("ja-JP", {
    timeZone: "Asia/Tokyo",
    year: "numeric",
    month: "2-digit",
  }).formatToParts(occurredAt);
  const year = monthParts.find(({ type }) => type === "year")?.value;
  const month = monthParts.find(({ type }) => type === "month")?.value;
  const currentTokyoMonth = `${year}-${month}`;
  const previousPurchaseDate = new Date(Date.UTC(Number(year), Number(month) - 2, 15));
  await postPurchase(request, {
    householdId,
    idempotencyKey: crypto.randomUUID(),
    occurredAt: occurredAt.toISOString(),
    merchant: "当月のE2E店舗",
    recording: { payer: { kind: "SHARED" } },
    items: [{ name: "当月の品目", amountYen: 100 }],
  });
  await postPurchase(request, {
    householdId,
    idempotencyKey: crypto.randomUUID(),
    occurredAt: previousPurchaseDate.toISOString(),
    merchant: "先月だけのE2E店舗",
    recording: { payer: { kind: "SHARED" } },
    items: [{ name: "先月の品目", amountYen: 50 }],
  });
  await page.goto(`/households/${householdId}/ledger`);
  await expect(page.getByText("先月だけのE2E店舗", { exact: true })).toBeVisible();
  await page.goto(`/households/${householdId}`);
  await expect(page.getByText("おかえりなさい")).toHaveCount(0);
  await page
    .getByRole("region", { name: "今月の家計" })
    .getByRole("link", { name: /月の支出/ })
    .click();
  await expect(page).toHaveURL(
    (url) =>
      url.pathname === `/households/${householdId}/analysis` &&
      url.searchParams.get("month") === currentTokyoMonth,
  );
  await expect(page.getByRole("heading", { name: "分析", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "確定のみ" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await page
    .getByRole("region", { name: "カテゴリ別" })
    .getByRole("link", { name: /^未分類/ })
    .click();
  await expect(page).toHaveURL(
    (url) =>
      url.pathname === `/households/${householdId}/ledger` &&
      url.searchParams.get("fromMonth") === currentTokyoMonth &&
      url.searchParams.get("toMonth") === currentTokyoMonth &&
      url.searchParams.get("categoryFilter") === "__uncategorized" &&
      url.searchParams.get("spendingScope") === "CONFIRMED",
  );
  await expect(page.getByRole("heading", { name: "帳簿", exact: true })).toBeVisible();
  await expect(page.getByRole("group", { name: "表示" }).getByRole("button")).toHaveText([
    "会計",
    "品目",
  ]);
  await expect(
    page.getByRole("button", { name: `期間: ${year}年${Number(month)}月を解除`, exact: true }),
  ).toBeVisible();
  await expect(page.getByText("当月のE2E店舗", { exact: true })).toBeVisible();
  await expect(page.getByText("先月だけのE2E店舗", { exact: true })).toHaveCount(0);

  const listUrl = page.url();
  const row = page.getByRole("button", { name: /当月のE2E店舗/ });
  await row.click();
  await expect(row).toHaveAttribute("aria-expanded", "true");
  const detailUrl = page.url();
  await page.goBack();
  await expect(page).toHaveURL(listUrl);

  await row.click();
  await expect(page).toHaveURL(detailUrl);
  await row.click();
  await expect(page).toHaveURL(listUrl);
  await page.goBack();
  await expect(page).toHaveURL((url) => url.pathname === `/households/${householdId}/analysis`);
  await page.goBack();
  await expect(page).toHaveURL(new RegExp(`/households/${householdId}/?$`));

  await page.goto(detailUrl);
  await expect(row).toHaveAttribute("aria-expanded", "true");
  await row.click();
  await expect(page).toHaveURL(listUrl);
});

test("精算で贈与を記録し、贈与の取引として保存する", async ({ page, request, baseURL }) => {
  const householdId = await createAuthenticatedHousehold(
    page,
    request,
    baseURL!,
    "送金の家計簿",
    true,
  );
  await page.goto(`/households/${householdId}/settlement`);
  await expect(page.getByRole("heading", { name: "精算", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "送金を記録", exact: true }).click();
  const transferForm = page.locator("form.settlement-transfer-entry-form");
  await transferForm.getByRole("radio", { name: "贈与", exact: true }).check();
  await expect(transferForm.getByRole("radio", { name: "贈与", exact: true })).toBeChecked();
  const amount = transferForm.getByLabel("金額 円", { exact: true });
  const saveTransfer = transferForm.getByRole("button", { name: "贈与を記録", exact: true });
  await amount.fill("1.5");
  await expect(amount).toHaveValue("1.5");
  await expect(saveTransfer).toBeDisabled();
  await amount.fill("123");
  await transferForm.getByLabel("メモ 任意", { exact: true }).fill("確認用の贈与");
  const transferResponse = page.waitForResponse(
    (candidate) =>
      candidate.url().endsWith("/graphql") &&
      String(candidate.request().postDataJSON()?.query ?? "").includes(
        "mutation SettlementRecordTransferMutation",
      ),
  );
  await saveTransfer.click();
  const transferPayload = graphqlEnvelopeSchema.parse(await (await transferResponse).json());
  expect(transferPayload.errors).toBeUndefined();
  const transfer = z
    .object({
      recordTransfer: z.object({
        __typename: z.literal("RecordTransferSuccess"),
        result: z.object({ id: z.string() }),
      }),
    })
    .parse(transferPayload.data).recordTransfer.result;
  const { node } = await graphql(
    request,
    `
      query SavedTransfer($id: ID!) {
        node(id: $id) {
          __typename
          ... on GiftTransferLedgerEntry {
            id
            description
            amountYen
          }
        }
      }
    `,
    z.object({
      node: z.object({
        __typename: z.literal("GiftTransferLedgerEntry"),
        id: z.string(),
        description: z.string(),
        amountYen: z.union([z.string(), z.number()]),
      }),
    }),
    { id: transfer.id },
  );
  expect(node.id).toBe(transfer.id);
  expect(node.description).toBe("確認用の贈与");
  expect(Number(node.amountYen)).toBe(123);
  await expect(page.getByText("送金を記録しました", { exact: true })).toBeVisible();
});

test("貼り付けた品目を確認し、既存の品目に追記して記録する", async ({ page, request, baseURL }) => {
  await page.setViewportSize({ width: 320, height: 700 });
  const householdId = await createAuthenticatedHousehold(page, request, baseURL!, "貼り付け確認");
  await page.goto(`/households/${householdId}`);
  await page.getByRole("link", { name: "買い物を追加" }).click();
  await page.getByRole("combobox", { name: "店名" }).fill("テストの商店");
  await page.getByLabel("品名", { exact: true }).fill("食パン");
  await page.getByLabel("金額", { exact: true }).fill("230");
  await page.getByRole("button", { name: "品目を追加", exact: true }).click();

  const openPaste = page.getByRole("button", { name: "品目を貼り付け" });
  await openPaste.click();
  const dialog = page.getByRole("dialog", { name: "品目を貼り付け" });
  const source = dialog.getByRole("textbox", { name: "コピーした表" });
  await expect(source).toBeFocused();
  await source.fill("品名\t金額\t備考\n値引き\t−￥４０円\tクーポン\n試供品\t不明\t");
  await expect(dialog.getByText("行3・列2: 金額は整数円で入力")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "1品目を追加" })).toBeDisabled();
  await dialog.getByRole("button", { name: "キャンセル" }).click();
  await expect(dialog).toBeHidden();
  await expect(openPaste).toBeFocused();

  await openPaste.click();
  await source.fill("品名\t金額\t備考\n値引き\t−￥４０円\tクーポン\n試供品\t0\t");
  const add = dialog.getByRole("button", { name: "2品目を追加" });
  await expect(add).toBeDisabled();
  await dialog.getByRole("button", { name: "列3を除外" }).click();
  await expect(add).toBeEnabled();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
  await add.click();
  await expect(dialog).toBeHidden();

  const saved = page.waitForResponse(
    (response) =>
      response.url().endsWith("/graphql") &&
      String(response.request().postDataJSON()?.query).includes(
        "mutation CreateAndPostPurchaseMutation",
      ),
  );
  await page.getByRole("button", { name: "記録する" }).click();
  const response = await saved;
  expect((await response.json()).data.createAndPostPurchase.__typename).toBe(
    "CreateAndPostPurchaseSuccess",
  );
  const input = response.request().postDataJSON().variables.input;
  expect(input.items).toMatchObject([
    { name: "食パン", amountYen: 230 },
    { name: "値引き", amountYen: -40 },
    { name: "試供品", amountYen: 0 },
  ]);
});

test("支払い方法がない新しい家計簿で、共用口座払いの買い物を記録する", async ({
  page,
  request,
  baseURL,
}) => {
  const width = Math.min(390, page.viewportSize()?.width ?? 390);
  await page.setViewportSize({ width, height: 700 });
  const pageErrors: Error[] = [];
  page.on("pageerror", (error) => pageErrors.push(error));
  const householdId = await createAuthenticatedHousehold(
    page,
    request,
    baseURL!,
    "はじめての家計簿",
    true,
  );
  const homeUrl = `/households/${householdId}`;
  let releaseDashboard!: () => void;
  const holdDashboard = new Promise<void>((resolve) => {
    releaseDashboard = resolve;
  });
  const dashboardOperation = "query HomeDashboardQuery";
  const routeDashboard = async (route: Route) => {
    const body = route.request().postData() ?? "";
    if (body.includes(dashboardOperation)) await holdDashboard;
    await route.continue();
  };
  await page.route("**/graphql", routeDashboard);
  const startPurchase = page.getByRole("link", { name: "買い物を追加", exact: true });
  let startY: number | undefined;
  try {
    await Promise.all([
      page.waitForRequest((req) => req.postData()?.includes(dashboardOperation) ?? false),
      page.goto(homeUrl),
    ]);
    await expect(startPurchase).toBeInViewport();
    await startPurchase.click({ trial: true });
    startY = (await startPurchase.boundingBox())?.y;
  } finally {
    releaseDashboard();
  }
  await expect(page.getByRole("link", { name: /月の支出/ })).toBeVisible();
  expect((await startPurchase.boundingBox())?.y).toBe(startY);
  await page.unroute("**/graphql", routeDashboard);
  await expect(page.getByText("買い物はまだありません")).toBeVisible();
  await expect(page.getByRole("heading", { name: "初期設定" })).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    width,
  );
  await startPurchase.click();
  await page.getByRole("combobox", { name: "店名" }).fill("パン屋");
  await page.getByLabel("品名", { exact: true }).fill("食パン");
  await page.getByLabel("金額", { exact: true }).fill("230");
  await page.getByRole("button", { name: "品目を追加" }).click();
  await page.getByLabel("品名", { exact: true }).first().fill("値引き");
  await page.getByLabel("金額", { exact: true }).first().fill("30");
  await page.getByRole("button", { name: "金額の正負を切り替える", exact: true }).click();
  await page.getByRole("button", { name: "品目を追加" }).click();
  const bread = page.getByRole("textbox", { name: "金額", exact: true }).nth(1);
  const discount = page.getByRole("textbox", { name: "金額", exact: true }).nth(2);
  const undo = page.getByRole("button", { name: "元に戻す", exact: true });
  const redo = page.getByRole("button", { name: "やり直す", exact: true });
  const total = page.locator(".composer-bottom .total-label");
  await bread.fill("");
  await bread.pressSequentially("235");
  await expect(total).toContainText("205");
  await undo.click();
  await expect(bread).toHaveValue("230");
  await expect(discount).toHaveValue("-30");
  await expect(total).toContainText("200");
  await redo.click();
  await expect(bread).toHaveValue("235");
  await expect(discount).toHaveValue("-30");
  await expect(total).toContainText("205");
  await bread.press("End");
  await bread.press("Backspace");
  await expect(bread).toHaveValue("23");
  await bread.press("Control+z");
  await expect(bread).toHaveValue("235");
  const breadName = page.getByLabel("品名", { exact: true }).nth(1);
  await breadName.press("End");
  await breadName.press("Backspace");
  await expect(breadName).toHaveValue("食パ");
  await breadName.press("Control+z");
  await expect(breadName).toHaveValue("食パン");
  await undo.click();
  await expect(bread).toHaveValue("230");
  await expect(discount).toHaveValue("-30");
  await expect(total).toContainText("200");
  await page.getByRole("button", { name: /値引きの負担割合/ }).click();
  await page.getByRole("button", { name: "円額を指定" }).click();
  await page.getByLabel("E2E Testerの負担額", { exact: true }).fill("0");
  await page.getByLabel("E2E Partnerの負担額", { exact: true }).fill("30");
  await page.getByRole("button", { name: "適用", exact: true }).click();
  await expect(
    page.getByRole("button", { name: /値引きの負担割合.*E2E Partner.*30/ }),
  ).toBeVisible();
  await page.getByLabel("品名", { exact: true }).first().fill("試供品");
  await page.getByLabel("金額", { exact: true }).first().fill("0");
  const payer = page.getByLabel("支払い元", { exact: true });
  await expect(payer).toHaveValue("UNKNOWN");
  await payer.selectOption("SHARED");
  await expect(page.getByLabel("品名", { exact: true }).first()).toHaveValue("試供品");
  await expect(page.getByLabel("金額", { exact: true }).first()).toHaveValue("0");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    width,
  );
  const sent = page.waitForResponse(
    (response) =>
      response.url().endsWith("/graphql") &&
      String(response.request().postDataJSON()?.query).includes(
        "mutation CreateAndPostPurchaseMutation",
      ),
  );
  await page.getByRole("button", { name: "記録する" }).click();
  const response = await sent;
  const input = response.request().postDataJSON().variables.input;
  expect(input.recording).toEqual({ payer: { kind: "SHARED" } });
  expect(input.datePrecision).toBe("DATE_ONLY");
  expect(input.items.map((item: { amountYen: number }) => item.amountYen)).toEqual([230, -30, 0]);
  expect(input).not.toHaveProperty("paymentAllocations");
  expect(input.items[0]).not.toHaveProperty("allocations");
  expect(input.items[1].memberAllocations).toEqual([{ memberId: expect.any(String), weight: 1 }]);
  const result = await response.json();
  expect(result.errors).toBeUndefined();
  expect(result.data.createAndPostPurchase.__typename).toBe("CreateAndPostPurchaseSuccess");
  expect(result.data.createAndPostPurchase.result.items[1].memberAllocations).toEqual([
    { memberId: input.items[1].memberAllocations[0].memberId, weight: 1, amountYen: -30 },
  ]);
  await expect(page.getByText("パン屋").first()).toBeVisible();
  await page.goto(homeUrl);
  await expect(page.getByRole("heading", { name: "最近の買い物" })).toBeVisible();
  await expect(page.getByRole("region", { name: "今月の家計" })).toBeVisible();
  await expect(page.getByText("買い物はまだありません")).toHaveCount(0);
  await expect(startPurchase).toBeInViewport();
  expect(pageErrors).toEqual([]);
});

test("確定済み会計は精算への影響を確認してから帳簿で取り消せる", async ({
  page,
  request,
  baseURL,
}) => {
  const householdId = await createAuthenticatedHousehold(page, request, baseURL!, "取消の家計簿");
  await postPurchase(request, {
    householdId,
    idempotencyKey: crypto.randomUUID(),
    occurredAt: "2026-01-10T00:00:00Z",
    merchant: "取消確認用の店",
    recording: { payer: { kind: "SHARED" } },
    items: [{ name: "品目", amountYen: 800 }],
  });
  const ledgerUrl = `/households/${householdId}/ledger`;
  await page.goto(ledgerUrl);
  await page.getByRole("button", { name: /取消確認用の店/ }).click();
  const remove = page.getByRole("button", { name: "会計を取り消す", exact: true });
  await remove.click();
  const dialog = page.getByRole("alertdialog", { name: "確定済みの会計を取り消しますか？" });
  await expect(dialog.getByText(/取消確認用の店.*800/)).toBeVisible();
  await expect(dialog.getByText("共用口座の記録上の残り")).toBeVisible();
  await dialog.getByRole("button", { name: "戻る" }).click();
  await expect(page.getByRole("button", { name: /取消確認用の店/ })).toBeVisible();
  await remove.click();
  await dialog.getByRole("button", { name: "取り消す", exact: true }).click();
  await expect(page.getByText("会計を取り消しました。", { exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("button", { name: /取消確認用の店/ })).toHaveCount(0);
});

test("帳簿検索は変換中に更新せず、結果を待つ間も入力欄と一覧を残す", async ({
  page,
  request,
  baseURL,
}) => {
  await page.setViewportSize({ width: 390, height: 820 });
  const householdId = await createAuthenticatedHousehold(
    page,
    request,
    baseURL!,
    "検索の家計簿",
    true,
  );
  await page.goto(`/households/${householdId}`);
  await page.getByRole("link", { name: "帳簿", exact: true }).click();
  const searchInput = page.getByRole("searchbox", { name: "店名・品名で検索" });
  const oldResults = page.getByText("まだ会計がありません");
  await expect(oldResults).toBeVisible();
  let releaseSearch!: () => void;
  const holdSearch = new Promise<void>((resolve) => {
    releaseSearch = resolve;
  });
  let submitted = 0;
  await page.route("**/graphql", async (route) => {
    const body = route.request().postData() ?? "";
    if (body.includes("query PurchasesQuery") && body.includes('"search":')) {
      submitted += 1;
      if (body.includes("牛乳")) await holdSearch;
    }
    await route.continue();
  });
  await page.clock.install();
  await searchInput.focus();
  await searchInput.evaluate((input) => input.setAttribute("data-e2e-preserved", "yes"));
  await searchInput.dispatchEvent("compositionstart");
  await searchInput.fill("ぎゅうにゅう");
  await page.clock.runFor(400);
  expect(submitted).toBe(0);
  await searchInput.fill("牛乳");
  await searchInput.dispatchEvent("compositionend", { data: "牛乳" });
  try {
    await page.clock.runFor(400);
    await expect.poll(() => submitted).toBe(1);
    await expect(searchInput).toHaveValue("牛乳");
    await expect(searchInput).toBeFocused();
    await expect(searchInput).toHaveAttribute("data-e2e-preserved", "yes");
    await expect(oldResults).toBeVisible();
    await expect(
      page.locator("[inert][aria-busy=true]").getByText("まだ会計がありません"),
    ).toBeVisible();
    await searchInput.evaluate((input: HTMLInputElement) => input.setSelectionRange(1, 1));
  } finally {
    releaseSearch();
  }
  await expect(page.getByText("「牛乳」に一致する会計はありません")).toBeVisible();
  await expect(searchInput).toBeFocused();
  await expect(searchInput).toHaveJSProperty("selectionStart", 1);
  await searchInput.fill("milk");
  await page.clock.runFor(400);
  await expect(page).toHaveURL(/search=milk/);
  await expect(searchInput).toHaveAttribute("data-e2e-preserved", "yes");
  await expect(searchInput).toBeFocused();
  await page.goBack();
  await expect(page.getByRole("heading", { name: "検索の家計簿" })).toBeVisible();
  await page.goForward();
  await expect(searchInput).toHaveValue("milk");
});

test("帳簿の検索エラーから入力欄を維持したまま再試行できる", async ({ page, request, baseURL }) => {
  const householdId = await createAuthenticatedHousehold(
    page,
    request,
    baseURL!,
    "検索再試行の家計簿",
    true,
  );
  await page.goto(`/households/${householdId}`);
  await page.getByRole("link", { name: "帳簿", exact: true }).click();
  await expect(page.getByText("まだ会計がありません")).toBeVisible();
  const search = page.getByRole("searchbox", { name: "店名・品名で検索" });
  await search.evaluate((input) => input.setAttribute("data-e2e-preserved", "yes"));
  let attempts = 0;
  await page.route("**/graphql", async (route) => {
    const body = route.request().postData() ?? "";
    if (body.includes("query PurchasesQuery") && body.includes('"search":"米"')) {
      attempts += 1;
      if (attempts === 1) {
        await route.fulfill({ status: 503, json: { errors: [{ message: "test failure" }] } });
        return;
      }
    }
    await route.continue();
  });
  await search.fill("米");
  await search.press("Enter");
  const error = page.getByRole("alert").filter({ hasText: "帳簿の一覧を読み込めませんでした" });
  await expect(error).toBeVisible();
  await expect(search).toBeFocused();
  await expect(search).toHaveValue("米");
  await expect(search).toHaveAttribute("data-e2e-preserved", "yes");
  await expect(page.getByRole("heading", { name: "帳簿", exact: true })).toBeVisible();
  await error.getByRole("button", { name: "再試行" }).click();
  await expect(page.getByText("「米」に一致する会計はありません")).toBeVisible();
  await expect(error).toHaveCount(0);
  await expect(search).toHaveAttribute("data-e2e-preserved", "yes");
  expect(attempts).toBe(2);
});

test("帳簿の品目数は全ページの一致件数を示し、負担は品目ごとに表示する", async ({
  page,
  request,
  baseURL,
}) => {
  test.setTimeout(90_000);
  await page.setViewportSize({ width: 390, height: 820 });
  const householdId = await createAuthenticatedHousehold(
    page,
    request,
    baseURL!,
    "品目の全件数",
    true,
  );
  const { household } = await graphql(
    request,
    "query ($id: ID!) { household(id: $id) { members { id role } } }",
    z.object({
      household: z.object({
        members: z.array(z.object({ id: z.string(), role: z.enum(["OWNER", "MEMBER"]) })),
      }),
    }),
    { id: householdId },
  );
  const owner = household.members.find(({ role }) => role === "OWNER")!;
  const partner = household.members.find(({ role }) => role === "MEMBER")!;
  const ownerOnly = [{ memberId: owner.id, weight: 1 }];
  const partnerOnly = [{ memberId: partner.id, weight: 1 }];
  const purchaseCount = 101;
  const testDate = new Date("2026-01-01T00:00:00Z").valueOf();
  for (let start = 1; start <= purchaseCount; start += 10) {
    await Promise.all(
      Array.from({ length: Math.min(10, purchaseCount - start + 1) }, (_, offset) => {
        const number = start + offset;
        const last = number === purchaseCount;
        return postPurchase(request, {
          householdId,
          idempotencyKey: crypto.randomUUID(),
          occurredAt: new Date(testDate + number * 60_000).toISOString(),
          merchant: "試験用スーパー",
          recording: { payer: { kind: "SHARED" } },
          items: [
            {
              name: `豆腐${number}`,
              amountYen: 300,
              memberAllocations: last
                ? [...ownerOnly, { memberId: partner.id, weight: 2 }]
                : ownerOnly,
            },
            ...(last
              ? [
                  { name: "緑茶", amountYen: 100, memberAllocations: ownerOnly },
                  { name: "豆腐値引き", amountYen: -30, memberAllocations: partnerOnly },
                  { name: "試供品", amountYen: 0 },
                ]
              : []),
          ],
        });
      }),
    );
  }

  const { purchases: saved } = await graphql(
    request,
    `
      query ($filter: PurchaseFilter!) {
        purchases(filter: $filter, first: 1) {
          edges {
            node {
              items {
                name
                memberAllocations {
                  memberId
                  weight
                  amountYen
                }
              }
            }
          }
        }
      }
    `,
    z.object({
      purchases: z.object({
        edges: z.array(
          z.object({
            node: z.object({
              items: z.array(
                z.object({
                  name: z.string(),
                  memberAllocations: z.array(
                    z.object({
                      memberId: z.string(),
                      weight: z.number(),
                      amountYen: z.number(),
                    }),
                  ),
                }),
              ),
            }),
          }),
        ),
      }),
    }),
    { filter: { householdId } },
  );
  const savedSample = saved.edges[0]?.node.items.find(({ name }) => name === "試供品");
  expect(savedSample?.memberAllocations).toHaveLength(2);
  expect(savedSample?.memberAllocations).toEqual(
    expect.arrayContaining([
      { memberId: owner.id, weight: 1, amountYen: 0 },
      { memberId: partner.id, weight: 1, amountYen: 0 },
    ]),
  );

  await page.goto(`/households/${householdId}/ledger?viewMode=items`);
  const summary = page.locator(".ledger-selection-controls").getByRole("status");
  await expect(summary).toHaveText("104品目");
  await expect(page.getByText("豆腐1", { exact: true })).toHaveCount(0);
  await page
    .getByText("豆腐2", { exact: true })
    .evaluate((item) => item.scrollIntoView({ block: "end" }));
  await expect(page.getByText("豆腐1", { exact: true })).toBeVisible();
  await expect(summary).toHaveText("104品目");

  const search = page.getByRole("searchbox", { name: "店名・品名で検索" });
  await search.fill("豆腐");
  await search.press("Enter");
  await expect(summary).toHaveText("102品目");
  await expect(search).toBeFocused();
  await expect(page.getByText("緑茶", { exact: true })).toHaveCount(0);
  const item = page.locator(".ledger-item-row").filter({ hasText: "豆腐101" });
  const discount = page.locator(".ledger-item-row").filter({ hasText: "豆腐値引き" });
  await expect(item).toContainText(/E2E Tester 33\.3%（[¥￥]100）/);
  await expect(item).toContainText(/E2E Partner 66\.7%（[¥￥]200）/);
  await expect(discount).toContainText(/E2E Partner 100%（-[¥￥]30）/);
  expect(await page.locator("html").evaluate((element) => element.scrollWidth)).toBeLessThanOrEqual(
    390,
  );

  await item.getByRole("button", { name: "豆腐101の会計を開く", exact: true }).click();
  await expect(page.getByText("緑茶", { exact: true })).toBeVisible();
  const details = page.locator(".expanded-item").filter({ hasText: "豆腐101" });
  await expect(details).toContainText(/E2E Tester 33\.3%（[¥￥]100）/);
  const sample = page.locator(".expanded-item").filter({ hasText: "試供品" });
  await expect(sample.getByText(/^[¥￥]0$/)).toHaveCount(1);
  const sampleBurden = sample.locator(".ledger-item-burden");
  await expect(sampleBurden).toContainText("E2E Tester 50%");
  await expect(sampleBurden).toContainText("E2E Partner 50%");
  await expect(sampleBurden).not.toContainText(/[¥￥]0/);
  await page.getByRole("button", { name: "品目一覧に戻る", exact: true }).click();
  await expect(
    item.getByRole("button", { name: "豆腐101の会計を開く", exact: true }),
  ).toBeFocused();
  await expect(search).toHaveValue("豆腐");
  await expect(summary).toHaveText("102品目");
});

for (const operation of ["SharedPurchaseDraftQuery", "SharedPurchaseDraftChangesSubscription"]) {
  const failsOnSubscribe = operation === "SharedPurchaseDraftChangesSubscription";
  const failure = failsOnSubscribe ? "更新通知" : "最新版の取得";
  test(`共有下書きの${failure}に失敗したら、書き込まずに同期を再開する`, async ({
    page,
    browser,
    request,
    baseURL,
  }) => {
    const householdId = await createAuthenticatedHousehold(
      page,
      request,
      baseURL!,
      `E2E共有下書き ${failure}`,
      true,
    );
    const { household } = await graphql(
      request,
      "query DraftOwner($id: ID!) { household(id: $id) { members { id role } } }",
      z.object({
        household: z.object({
          members: z.array(z.object({ id: z.string(), role: z.string() })),
        }),
      }),
      { id: householdId },
    );
    const owner = household.members.find(({ role }) => role === "OWNER")!;
    const payload = {
      merchant: "青果店",
      occurredAt: "2026-12-18T18:30",
      itemName: "",
      itemAmount: "",
      categoryId: "",
      ...(failsOnSubscribe
        ? {}
        : {
            recording: {
              payer: { kind: "MEMBER", memberId: owner.id },
              memberAllocations: [{ memberId: owner.id, weight: 1 }],
            },
          }),
      items: failsOnSubscribe
        ? []
        : [
            {
              key: "draft-item",
              name: "りんご",
              amount: "480",
              categoryId: "",
              allocations: [],
              memberAllocations: [{ memberId: owner.id, weight: 1 }],
            },
          ],
    };
    const { createSharedPurchaseDraft } = await graphql(
      request,
      `
        mutation SeedSharedPurchaseDraft($input: CreateSharedPurchaseDraftInput!) {
          createSharedPurchaseDraft(input: $input) {
            ... on CreateSharedPurchaseDraftSuccess {
              result {
                id
              }
            }
          }
        }
      `,
      z.object({ createSharedPurchaseDraft: z.object({ result: z.object({ id: z.string() }) }) }),
      {
        input: {
          householdId,
          payload: JSON.stringify(payload),
        },
      },
    );
    if (!failsOnSubscribe) {
      await graphql(
        request,
        `
          mutation InvalidSharedDraftMember($input: UpdateSharedPurchaseDraftInput!) {
            updateSharedPurchaseDraft(input: $input) {
              ... on SharedPurchaseDraftUserError {
                code
              }
            }
          }
        `,
        z.object({ updateSharedPurchaseDraft: z.object({ code: z.literal("BAD_INPUT") }) }),
        {
          input: {
            id: createSharedPurchaseDraft.result.id,
            expectedRevision: 1,
            payload: JSON.stringify({
              ...payload,
              recording: { payer: { kind: "MEMBER", memberId: crypto.randomUUID() } },
            }),
          },
        },
      );
    }
    const path = `/households/${householdId}/drafts/${createSharedPurchaseDraft.result.id}`;
    await page.goto(path);
    const merchantA = page.getByRole("combobox", { name: "店名" });
    await expect(merchantA).toHaveValue("青果店", { timeout: 15_000 });

    const partner = await browser.newContext({
      viewport: { width: 390, height: 820 },
      serviceWorkers: "block",
    });
    try {
      await partner.addCookies([
        {
          name: "horse_session",
          value: "horse-e2e-partner-session-token",
          url: baseURL!,
          httpOnly: true,
          sameSite: "Lax",
        },
      ]);
      const other = await partner.newPage();
      const partnerWrites: string[] = [];
      other.on("request", (outgoing) => {
        if (!outgoing.url().endsWith("/graphql")) return;
        const query = String(outgoing.postDataJSON()?.query ?? "");
        if (query.startsWith("mutation UpdateSharedPurchaseDraftMutation"))
          partnerWrites.push(query);
      });
      await other.addInitScript(
        (fault) => {
          let failing = fault.failsOnSubscribe;
          window.addEventListener("test-fail-draft-read", () => {
            failing = true;
          });
          window.addEventListener("test-restore-draft-network", () => {
            failing = false;
          });
          const realFetch = window.fetch.bind(window);
          window.fetch = async (input, init) => {
            if (
              failing &&
              typeof init?.body === "string" &&
              init.body.includes(`${fault.operation}(`)
            ) {
              return fault.failsOnSubscribe
                ? Response.json({
                    errors: [{ message: "Subscriptions are not supported on this transport." }],
                  })
                : new Response(null, { status: 503 });
            }
            return realFetch(input, init);
          };
        },
        { operation, failsOnSubscribe },
      );
      await other.goto(new URL(path, baseURL).href);
      const merchantB = other.getByRole("combobox", { name: "店名" });
      await expect(merchantB).toHaveValue("青果店", { timeout: 15_000 });
      const retry = other.getByRole("button", { name: /再試行|同期を再開/ });
      if (failsOnSubscribe) await expect(retry).toBeVisible();
      else await other.evaluate(() => window.dispatchEvent(new Event("test-fail-draft-read")));

      const save = async (name: string) => {
        const saveResponse = page.waitForResponse((response) => {
          if (!response.url().endsWith("/graphql")) return false;
          const post = response.request().postDataJSON();
          return (
            String(post?.query ?? "").startsWith("mutation UpdateSharedPurchaseDraftMutation") &&
            typeof post?.variables?.payload === "string" &&
            JSON.parse(post.variables.payload).merchant === name
          );
        });
        await merchantA.fill(name);
        const result = graphqlEnvelopeSchema.parse(await (await saveResponse).json());
        expect(result.errors).toBeUndefined();
        expect(result.data).toMatchObject({
          updateSharedPurchaseDraft: { __typename: "UpdateSharedPurchaseDraftSuccess" },
        });
      };
      await save("青果店 東口");
      await expect(retry).toBeVisible({ timeout: 12_000 });
      await expect(merchantB).toHaveValue("青果店");
      await other.evaluate(() => window.dispatchEvent(new Event("test-restore-draft-network")));
      await retry.click();
      await expect(merchantB).toHaveValue("青果店 東口");
      await expect(retry).toBeHidden();
      await save("青果店 西口");
      await expect(merchantB).toHaveValue("青果店 西口", { timeout: 12_000 });
      if (!failsOnSubscribe) {
        await expect(other.getByRole("combobox", { name: "支払い元" })).toHaveValue(
          `member:${owner.id}`,
        );
      }
      expect(partnerWrites).toEqual([]);
    } finally {
      await partner.close();
    }
  });
}
