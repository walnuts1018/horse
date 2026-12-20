import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { expect, it, vi } from "vitest";

function asset(name: string) {
  return readFileSync(new URL(`../../../public/${name}`, import.meta.url), "utf8");
}

it("only an explicit purchase entry path grants access to the scoped offline draft", () => {
  const f = runInNewContext(
    asset("offline-shell.js").replace("void start();", "householdForDraftPath;"),
  );
  expect(f("/")).toBeUndefined();
  expect(f("/households/other/ledger")).toBeUndefined();
  expect(f("/households/%/new")).toBeUndefined();
  expect(f("/households/home%3A1/new")).toBe("home:1");

  const link = runInNewContext(
    asset("offline-shell.js").replace("void start();", "canLinkToDraft;"),
  );
  expect(link("/households/home%3A1/ledger", "home:1")).toBe(true);
  expect(link("/households/other/ledger", "home:1")).toBe(false);
});

it("does not overwrite another tab's edited, cleared or missing draft", () => {
  const compare = runInNewContext(
    asset("offline-shell.js").replace("void start();", "mayReplaceDraft;"),
  );
  const original = {
    storageKey: "key",
    merchant: "shop",
    occurredAt: "2026-01-01",
    itemName: "",
    itemAmount: "",
    categoryId: "",
    items: [],
  };
  expect(compare(original, { ...original }, "key")).toBe(true);
  expect(compare(original, { ...original, merchant: "another shop" }, "key")).toBe(false);
  expect(compare(original, { ...original, cleared: true }, "key")).toBe(false);
  expect(compare(original, undefined, "key")).toBe(false);
});

it.each(["current", "unavailable", "old HTML", "old script"])(
  "only activates after caching a current offline shell (%s)",
  async (scenario) => {
    const handlers: Record<string, (event: unknown) => void> = {};
    const origin = "https://horse.sample.walnuts.dev";
    let completeCache!: () => void;
    let failCache!: (error: Error) => void;
    const cached = new Promise<void>((resolve, reject) => {
      completeCache = resolve;
      failCache = reject;
    });
    let startCache!: () => void;
    const started = new Promise<void>((resolve) => (startCache = resolve));
    const addAll = vi.fn((_requests: Request[]) => {
      startCache();
      return cached;
    });
    const match = (url: string) => {
      if (url === "/offline.html") {
        return new Response(
          scenario === "old HTML" ? "<!doctype html><html></html>" : asset("offline.html"),
        );
      }
      if (url === "/offline-shell.js") {
        return new Response(scenario === "old script" ? "void 0;" : asset("offline-shell.js"));
      }
      return undefined;
    };
    const skipWaiting = vi.fn();
    runInNewContext(asset("service-worker.js"), {
      URL,
      Request,
      Response,
      fetch: vi.fn(),
      caches: { open: vi.fn().mockResolvedValue({ addAll, match }) },
      self: {
        location: { origin },
        skipWaiting,
        addEventListener(event: string, cb: (event: unknown) => void) {
          handlers[event] = cb;
        },
      },
    });
    let waited: Promise<unknown> | undefined;
    handlers.install?.({ waitUntil: (promise: Promise<unknown>) => (waited = promise) });
    await started;
    expect(
      addAll.mock.calls[0]?.[0].map(({ url, cache }) => [new URL(url).pathname, cache]),
    ).toEqual([
      ["/offline.html", "reload"],
      ["/offline-shell.js", "reload"],
      ["/icons/horse-192.png", "reload"],
    ]);
    expect(skipWaiting).not.toHaveBeenCalled();
    if (scenario === "unavailable") {
      failCache(new Error("assets unavailable"));
      await expect(waited).rejects.toThrow("assets unavailable");
      expect(skipWaiting).not.toHaveBeenCalled();
      return;
    }
    completeCache();
    if (scenario === "current") {
      await waited;
      expect(skipWaiting).toHaveBeenCalledOnce();
    } else {
      await expect(waited).rejects.toThrow("Offline shell generation mismatch");
      expect(skipWaiting).not.toHaveBeenCalled();
    }
  },
);

it("builds a scoped outbox purchase using both saved and currently entered items", () => {
  const makeInput = runInNewContext(
    asset("offline-shell.js").replace("void start();", "purchaseInput;"),
  );
  const scope = { householdId: "household", accounts: [{ id: "account", name: "銀行" }] };
  const draft = {
    occurredAt: "2026-12-18T19:00",
    paymentAccountId: "account",
    merchant: " 店舗 ",
    itemName: "パン",
    itemAmount: "50",
    items: [{ name: "牛乳", amount: "200", allocations: [] }],
  };
  expect(makeInput(draft, scope, "account", "purchase-id")).toMatchObject({
    idempotencyKey: "purchase-id",
    householdId: "household",
    // 入力はAsia/Tokyoの壁時計として解釈する。
    occurredAt: "2026-12-18T10:00:00.000Z",
    merchant: "店舗",
    items: [
      { name: "牛乳", amountYen: 200 },
      { name: "パン", amountYen: 50 },
    ],
    paymentAllocations: [{ paymentAccountId: "account", amountYen: 250 }],
  });
  expect(() =>
    makeInput({ ...draft, occurredAt: "invalid" }, scope, "account", "purchase-id"),
  ).toThrow("購入日");
  expect(() => makeInput(draft, scope, "foreign-account", "purchase-id")).toThrow("支払い元");
  expect(() => makeInput({ ...draft, itemAmount: "" }, scope, "account", "purchase-id")).toThrow(
    "品目名と金額",
  );
});

it("keeps a signed recorded purchase, payer, and member shares without legacy accounts", () => {
  const makeInput = runInNewContext(
    asset("offline-shell.js").replace("void start();", "purchaseInput;"),
  );
  const scope = {
    householdId: "household",
    accounts: [],
    members: [{ id: "member", name: "本人" }],
  };
  const weights = [{ memberId: "member", weight: 3 }];
  const draft = {
    occurredAt: "2026-12-18",
    merchant: "店舗",
    itemName: "",
    itemAmount: "",
    items: [
      { name: "返品", amount: "-100", allocations: [], memberAllocations: weights },
      { name: "試供品", amount: "0", allocations: [] },
    ],
    recording: {
      payer: { kind: "SHARED" },
      paymentIdentifier: "末尾 1234",
      memberAllocations: weights,
    },
  };
  const queued = makeInput(draft, scope, "", "purchase-id");
  expect(queued).toMatchObject({
    occurredAt: "2026-12-17T15:00:00.000Z",
    datePrecision: "DATE_ONLY",
    recording: draft.recording,
    items: [
      { name: "返品", amountYen: -100, memberAllocations: weights },
      { name: "試供品", amountYen: 0 },
    ],
  });
  expect(queued).not.toHaveProperty("paymentAllocations");
  expect(makeInput({ ...draft, recording: undefined }, scope, "", "new-id")).toMatchObject({
    recording: { payer: { kind: "UNKNOWN" } },
  });
  expect(() =>
    makeInput(
      { ...draft, recording: { payer: { kind: "MEMBER", memberId: "outside" } } },
      scope,
      "",
      "foreign",
    ),
  ).toThrow("支払い元");
});

it.each([
  ["2026-12-20T00:00", "2026-12-19T15:00:00.000Z", "DATE_TIME"],
  ["2026-12-20T12:34:56", "2026-12-20T03:34:56.000Z", "DATE_TIME"],
  ["2026-12-20", "2026-12-19T15:00:00.000Z", "DATE_ONLY"],
])("preserves the offline purchase time in %s", (occurredAt, expected, datePrecision) => {
  const makeInput = runInNewContext(
    asset("offline-shell.js").replace("void start();", "purchaseInput;"),
  );
  const scope = { householdId: "household", accounts: [{ id: "account", name: "銀行" }] };
  const draft = { occurredAt, merchant: "", itemName: "米", itemAmount: "125", items: [] };
  expect(makeInput(draft, scope, "account", "operation")).toMatchObject({
    occurredAt: expected,
    datePrecision,
    idempotencyKey: "operation",
  });
  expect(() =>
    makeInput({ ...draft, occurredAt: "2026-02-30T12:34:56" }, scope, "account", "operation"),
  ).toThrow("購入日");
});

it("labels pending and failed outbox entries separately", () => {
  const label = runInNewContext(
    asset("offline-shell.js").replace("void start();", "outboxStatusLabel;"),
  );
  expect(label({ pending: 0, failed: 0 })).toBe("");
  expect(label({ pending: 2, failed: 0 })).toBe("送信待ち 2件");
  expect(label({ pending: 0, failed: 1 })).toBe("送信失敗 1件");
  expect(label({ pending: 2, failed: 1 })).toBe("送信待ち 2件（送信失敗 1件）");
});

it("renders and parses offline datetimes in Asia/Tokyo independent of the process timezone", () => {
  const tokyo = runInNewContext(
    asset("offline-shell.js").replace("void start();", "tokyoDateTimeLocal;"),
  );
  expect(tokyo(new Date("2026-03-01T03:00:00Z"))).toBe("2026-03-01T12:00:00");
  expect(tokyo(new Date("2026-12-31T15:30:56Z"))).toBe("2027-01-01T00:30:56");
});

it("serves the offline shell script from Cache Storage without intercepting API navigation", async () => {
  const handlers: Record<string, (event: unknown) => void> = {};
  const match = vi.fn().mockResolvedValue("cached offline editor");
  const fetch = vi.fn().mockRejectedValue(new Error("offline"));
  runInNewContext(asset("service-worker.js"), {
    URL,
    Response,
    fetch,
    caches: { open: vi.fn().mockResolvedValue({ match }) },
    self: {
      location: { origin: "https://horse.sample.walnuts.dev" },
      addEventListener(event: string, cb: (event: unknown) => void) {
        handlers[event] = cb;
      },
    },
  });
  const response = vi.fn();
  if (!handlers.fetch) throw new Error("fetch handler not registered");
  handlers.fetch({
    request: {
      url: "https://horse.sample.walnuts.dev/offline-shell.js",
      destination: "script",
      method: "GET",
    },
    respondWith: response,
  });
  expect(response).toHaveBeenCalledTimes(1);
  await expect(response.mock.calls[0]?.[0]).resolves.toBe("cached offline editor");
  expect(match).toHaveBeenCalledWith("/offline-shell.js");
  expect(fetch).not.toHaveBeenCalled();

  for (const path of ["/graphql", "/exports/households/household?format=json"]) {
    const restricted = vi.fn();
    handlers.fetch({
      request: {
        url: `https://horse.sample.walnuts.dev${path}`,
        destination: "",
        method: "GET",
        mode: "navigate",
      },
      respondWith: restricted,
    });
    expect(restricted).not.toHaveBeenCalled();
  }
});
