import { describe, expect, it, vi } from "vitest";

import { loadConflictBaseline } from "./conflict-baseline";

describe("loadConflictBaseline", () => {
  it("reports a read failure without rejecting", async () => {
    const reportError = vi.fn();
    const refresh = vi.fn();

    await expect(
      loadConflictBaseline({
        readLatest: () => Promise.reject(new Error("network error")),
        refresh,
        apply: vi.fn(),
        reportError,
        fallbackMessage: "conflict",
      }),
    ).resolves.toBeUndefined();
    expect(reportError).toHaveBeenCalledWith("network error（最新の記録を取得できませんでした）");
    expect(refresh).not.toHaveBeenCalled();
  });

  it("applies the latest record after refreshing", async () => {
    const order: string[] = [];

    await loadConflictBaseline({
      readLatest: async () => ({ revision: 2 }),
      refresh: async () => {
        order.push("refresh");
      },
      apply: (latest) => order.push(`apply:${latest.revision}`),
      reportError: vi.fn(),
      fallbackMessage: "conflict",
    });

    expect(order).toEqual(["refresh", "apply:2"]);
  });

  it("reports the fallback when the record no longer exists", async () => {
    const reportError = vi.fn();

    await loadConflictBaseline({
      readLatest: async () => undefined,
      refresh: vi.fn(),
      apply: vi.fn(),
      reportError,
      fallbackMessage: "記録が見つかりません",
    });

    expect(reportError).toHaveBeenCalledWith("記録が見つかりません");
  });
});
