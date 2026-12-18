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

it("serves the offline shell script from Cache Storage without intercepting MCP", async () => {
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
  handlers.fetch({
    request: {
      url: "https://horse.sample.walnuts.dev/offline-shell.js",
      destination: "script",
      method: "GET",
    },
    respondWith: response,
  });
  expect(response).toHaveBeenCalledTimes(1);
  await expect(response.mock.calls[0][0]).resolves.toBe("cached offline editor");
  expect(match).toHaveBeenCalledWith("/offline-shell.js");
  expect(fetch).not.toHaveBeenCalled();

  const restricted = vi.fn();
  handlers.fetch({
    request: { url: "https://horse.sample.walnuts.dev/mcp", destination: "", method: "GET" },
    respondWith: restricted,
  });
  expect(restricted).not.toHaveBeenCalled();
});
