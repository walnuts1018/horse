import { afterEach, describe, expect, it, vi } from "vitest";

import { createRelayEnvironment, getRelayEnvironment } from "./household";

function sseResponse(chunks: Uint8Array[]): Response {
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) {
        controller.enqueue(chunk);
      }
      controller.close();
    },
  });
  return new Response(stream, {
    status: 200,
    headers: { "content-type": "text/event-stream" },
  });
}

describe("Relay environment and SSE subscription", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("reconstructs multibyte UTF-8 chunks across SSE boundaries and stops on complete", async () => {
    const payload = JSON.stringify({
      data: {
        purchaseChanges: {
          cursor: "cursor-1",
          merchant: "スーパーあいう",
        },
      },
    });
    const fullBytes = new TextEncoder().encode(
      `event: next\ndata: ${payload}\n\nevent: complete\n\n`,
    );
    const fragmented: Uint8Array[] = [];
    for (let i = 0; i < fullBytes.length; i += 2) {
      fragmented.push(fullBytes.slice(i, i + 2));
    }

    const fetchMock = vi.fn().mockResolvedValueOnce(sseResponse(fragmented));
    vi.stubGlobal("fetch", fetchMock);

    const env = createRelayEnvironment();
    const received: unknown[] = [];
    let completedCount = 0;
    let errored: unknown;

    await new Promise<void>((resolve) => {
      const subscription = env
        .getNetwork()
        .execute(
          {
            cacheID: "PurchaseChangesSubscription",
            id: null,
            name: "PurchaseChangesSubscription",
            operationKind: "subscription",
            text: "subscription PurchaseChangesSubscription { purchaseChanges { cursor } }",
            metadata: {},
          },
          {},
          {},
        )
        .subscribe({
          next(value) {
            received.push(value);
          },
          complete() {
            completedCount += 1;
            resolve();
          },
          error(error: unknown) {
            errored = error;
            resolve();
          },
        });
      setTimeout(() => {
        subscription.unsubscribe();
        resolve();
      }, 2000);
    });

    expect(errored).toBeUndefined();
    expect(completedCount).toBe(1);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(received).toHaveLength(1);
    expect(received[0]).toMatchObject({
      data: {
        purchaseChanges: {
          cursor: "cursor-1",
          merchant: "スーパーあいう",
        },
      },
    });
  });

  it("cancels retry sleep timer immediately on dispose", async () => {
    vi.useFakeTimers();
    const fetchMock = vi.fn().mockRejectedValue(new TypeError("network down"));
    vi.stubGlobal("fetch", fetchMock);

    const env = createRelayEnvironment();
    const sub = env
      .getNetwork()
      .execute(
        {
          cacheID: "TestSub",
          id: null,
          name: "TestSub",
          operationKind: "subscription",
          text: "subscription TestSub { purchaseChanges { cursor } }",
          metadata: {},
        },
        {},
        {},
      )
      .subscribe({});

    await vi.advanceTimersByTimeAsync(10);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    sub.unsubscribe();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("creates isolated Relay environments per call and on SSR", () => {
    const first = createRelayEnvironment();
    const second = createRelayEnvironment();
    expect(first).not.toBe(second);
    expect(first.getStore()).not.toBe(second.getStore());

    vi.stubGlobal("window", undefined);
    const ssrFirst = getRelayEnvironment();
    const ssrSecond = getRelayEnvironment();
    expect(ssrFirst).not.toBe(ssrSecond);
  });
});
