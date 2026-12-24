import {
  Environment,
  Network,
  Observable,
  RecordSource,
  Store,
  type GraphQLResponse,
} from "relay-runtime";

import { isRecord } from "../lib/guard";
import { ApiError } from "./errors";

type GraphQLIssue = { message: string; extensions?: Record<string, unknown> };
type GraphQLPayload = { data?: Record<string, unknown> | null; errors?: GraphQLIssue[] };

function readGraphQLIssue(value: unknown): GraphQLIssue | null {
  if (!isRecord(value) || typeof value.message !== "string") return null;
  const extensions = value.extensions;
  if (extensions !== undefined && !isRecord(extensions)) return null;
  return { message: value.message, extensions };
}

/** JSONレスポンスをGraphQLのペイロードとして検証する。検証できない場合はnull。 */
function readGraphQLPayload(value: unknown): GraphQLPayload | null {
  if (!isRecord(value)) return null;
  const data = value.data;
  if (data !== undefined && data !== null && !isRecord(data)) return null;
  const rawErrors = value.errors;
  if (rawErrors === undefined) return { data };
  if (!Array.isArray(rawErrors)) return null;
  const errors: GraphQLIssue[] = [];
  for (const rawError of rawErrors) {
    const issue = readGraphQLIssue(rawError);
    if (!issue) return null;
    errors.push(issue);
  }
  return { data, errors };
}

function toGraphQLResponse(payload: GraphQLPayload): GraphQLResponse | null {
  const { data, errors } = payload;
  if (data !== undefined && data !== null) {
    return errors?.length ? { data, errors } : { data };
  }
  return errors?.length ? { errors } : null;
}

function issueCode(issue: GraphQLIssue): string | undefined {
  const code = issue.extensions?.code;
  return typeof code === "string" ? code : undefined;
}

/**
 * 購読ストリームは一時的なサーバー障害だけ再試行する。
 * 認証・入力エラーは再試行しても回復せず、無限に接続を繰り返すだけになる。
 */
function isRetryableSubscriptionError(error: ApiError) {
  return (
    error.status === 429 ||
    (error.status !== undefined && error.status >= 500) ||
    [
      "SERVER_ERROR",
      "INTERNAL",
      "INTERNAL_SERVER_ERROR",
      "SERVICE_UNAVAILABLE",
      "BAD_GATEWAY",
      "GATEWAY_TIMEOUT",
    ].includes(error.code ?? "")
  );
}

function sleepWithSignal(ms: number, signal: AbortSignal): Promise<void> {
  if (signal.aborted) return Promise.resolve();
  return new Promise((resolve) => {
    const onAbort = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", onAbort);
      resolve();
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    signal.addEventListener("abort", onAbort, { once: true });
  });
}
let browserEnvironment: Environment | undefined;

export function createRelayEnvironment(): Environment {
  const network = Network.create(
    async (operation, variables) => {
      const response = await fetch("/graphql", {
        method: "POST",
        credentials: "include",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ query: operation.text, variables }),
      });
      if (!response.ok)
        throw new ApiError(`GraphQL API returned ${response.status}`, undefined, response.status);
      const payload = readGraphQLPayload(await response.json());
      if (!payload) throw new ApiError("GraphQL API returned an invalid response");
      const issue = payload.errors?.[0];
      if (issue) throw new ApiError(issue.message, issueCode(issue));
      const graphQLResponse = toGraphQLResponse(payload);
      if (!graphQLResponse) throw new ApiError("GraphQL API returned an invalid response");
      return graphQLResponse;
    },
    (operation, variables) =>
      Observable.create<GraphQLResponse>((sink) => {
        const controller = new AbortController();
        // abortはawaitの合間に他から走るため、narrowingを避ける関数経由で都度読む
        const isAborted = () => controller.signal.aborted;
        let after = typeof variables.after === "string" ? variables.after : undefined;

        const run = async () => {
          let retryDelay = 1000;
          for (;;) {
            if (controller.signal.aborted) return;
            try {
              const response = await fetch("/graphql", {
                method: "POST",
                credentials: "include",
                headers: {
                  accept: "text/event-stream",
                  "content-type": "application/json",
                },
                body: JSON.stringify({
                  query: operation.text,
                  variables: after === undefined ? variables : { ...variables, after },
                }),
                signal: controller.signal,
              });
              if (!response.ok)
                throw new ApiError(
                  `GraphQL API returned ${response.status}`,
                  undefined,
                  response.status,
                );
              const contentType = response.headers.get("content-type")?.split(";")[0]?.trim();
              if (contentType?.toLowerCase() !== "text/event-stream" || !response.body) {
                void response.body?.cancel().catch(() => undefined);
                throw new ApiError("GraphQL subscription did not return an event stream");
              }

              const reader = response.body.getReader();
              const decoder = new TextDecoder();
              let buffer = "";
              let completed = false;
              const drainBuffer = () => {
                for (;;) {
                  const boundary = /\r?\n\r?\n/.exec(buffer);
                  if (!boundary) break;
                  const frame = buffer.slice(0, boundary.index).replace(/\r\n/g, "\n");
                  buffer = buffer.slice(boundary.index + boundary[0].length);
                  let eventName = "message";
                  const data: string[] = [];
                  for (const line of frame.split("\n")) {
                    if (line.startsWith("event:")) eventName = line.slice(6).trim();
                    if (line.startsWith("data:")) data.push(line.slice(5).trimStart());
                  }
                  if (eventName === "complete") {
                    completed = true;
                    break;
                  }
                  if (eventName !== "next" || data.length === 0) continue;
                  let parsed: unknown;
                  try {
                    parsed = JSON.parse(data.join("\n"));
                  } catch {
                    continue;
                  }
                  const payload = readGraphQLPayload(parsed);
                  if (!payload) continue;
                  const issue = payload.errors?.[0];
                  if (issue) throw new ApiError(issue.message, issueCode(issue));
                  const firstEntry = payload.data ? Object.values(payload.data)[0] : undefined;
                  if (isRecord(firstEntry) && typeof firstEntry.cursor === "string") {
                    after = firstEntry.cursor;
                  }
                  const frameResponse = toGraphQLResponse(payload);
                  if (!frameResponse) continue;
                  sink.next(frameResponse);
                  retryDelay = 1000;
                }
              };
              for (;;) {
                if (isAborted()) break;
                const { done, value } = await reader.read();
                if (done) {
                  buffer += decoder.decode();
                  drainBuffer();
                  break;
                }
                buffer += decoder.decode(value, { stream: true });
                drainBuffer();
                if (completed) break;
              }
              await reader.cancel().catch(() => undefined);
              if (isAborted()) return;
              if (completed) {
                sink.complete();
                return;
              }
            } catch (error) {
              if (isAborted()) return;
              if (error instanceof ApiError && !isRetryableSubscriptionError(error)) {
                sink.error(error);
                return;
              }
            }

            await sleepWithSignal(retryDelay, controller.signal);
            retryDelay = Math.min(retryDelay * 2, 10_000);
          }
        };

        void run();
        return () => {
          controller.abort();
        };
      }),
  );
  return new Environment({ network, store: new Store(new RecordSource()) });
}

export function getRelayEnvironment() {
  if (typeof window === "undefined") return createRelayEnvironment();
  if (!browserEnvironment) browserEnvironment = createRelayEnvironment();
  return browserEnvironment;
}
