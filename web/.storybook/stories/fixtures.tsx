import {
  RouterProvider,
  createMemoryHistory,
  createRootRoute,
  createRouter,
} from "@tanstack/react-router";
import { createContext, Suspense, useContext, useState, type ReactNode } from "react";
import { RelayEnvironmentProvider } from "react-relay";
import { z } from "zod";

import { QueryProvider } from "../../src/app/data/query-provider";
import { getRelayEnvironment, type Household } from "../../src/shared/api";
import { ConfirmDialogProvider } from "../../src/shared/ui";

export const storyViewerId = "story-hanako";
export const storyOtherMemberId = "story-taro";
export const storySharedPoolId = "story-shared-pool";
export const storyCardId = "story-card";
export const storyBankId = "story-bank";
export const storyPersonalBankId = "story-personal-bank";
export const storyFoodCategoryId = "story-food";
export const storyDailyCategoryId = "story-daily";

export const storyHousehold: Household = {
  id: "story-household",
  name: "うちの家計",
  revision: 1,
  members: [
    { id: storyViewerId, displayName: "花子", loginLinked: true, role: "OWNER" },
    { id: storyOtherMemberId, displayName: "太郎", loginLinked: true, role: "MEMBER" },
  ],
  pools: [
    {
      __typename: "SharedPool",
      id: storySharedPoolId,
      name: "生活費",
      defaultShareWeight: 100,
      fundingShares: [
        { memberId: storyViewerId, memberName: "花子", weight: 50 },
        { memberId: storyOtherMemberId, memberName: "太郎", weight: 50 },
      ],
      settlementPolicy: "BALANCE_TO_STANDARD",
      fundingRuleVersion: 1,
    },
    {
      __typename: "PersonalPool",
      id: "story-personal-pool",
      name: "花子",
      defaultShareWeight: 100,
      ownerMemberId: storyViewerId,
      fundingShares: [{ memberId: storyViewerId, memberName: "花子", weight: 100 }],
      fundingRuleVersion: 1,
    },
  ],
  accounts: [
    { id: storyBankId, name: "共用口座", kind: "BANK", poolId: storySharedPoolId },
    {
      id: storyCardId,
      name: "家族カード",
      kind: "CARD",
      poolId: storySharedPoolId,
      cardLast4: "1234",
    },
    { id: storyPersonalBankId, name: "花子の口座", kind: "BANK", poolId: "story-personal-pool" },
  ],
  categories: [
    { id: storyFoodCategoryId, name: "食費", archived: false },
    { id: storyDailyCategoryId, name: "日用品", archived: false },
  ],
  defaultAllocation: [{ poolId: storySharedPoolId, poolName: "生活費", weight: 100 }],
};

const PageContext = createContext<ReactNode>(null);

function Page() {
  return <main className="page-content">{useContext(PageContext)}</main>;
}

export function StorySurface({ children }: { children: ReactNode }) {
  const [router] = useState(() =>
    createRouter({
      routeTree: createRootRoute({ component: Page, notFoundComponent: Page }),
      history: createMemoryHistory({ initialEntries: ["/"] }),
      defaultPendingMinMs: 0,
    }),
  );

  return (
    <div className="app-shell">
      <div className="main-area" style={{ marginInlineStart: 0 }}>
        <QueryProvider>
          <RelayEnvironmentProvider environment={getRelayEnvironment()}>
            <ConfirmDialogProvider>
              <PageContext.Provider value={children}>
                <Suspense fallback={null}>
                  <RouterProvider router={router} />
                </Suspense>
              </PageContext.Provider>
            </ConfirmDialogProvider>
          </RelayEnvironmentProvider>
        </QueryProvider>
      </div>
    </div>
  );
}

type GraphqlResolver = (
  variables: Record<string, unknown>,
) => Record<string, unknown> | Promise<Record<string, unknown>>;

const fixtureGraphqlRequest = z.object({
  query: z.string(),
  variables: z.record(z.string(), z.unknown()).default({}),
});

export function mockStoryApi({
  graphql = {},
  graphqlEvents,
  http,
}: {
  graphql?: Record<string, GraphqlResolver>;
  graphqlEvents?: () => ReadableStream<Uint8Array>;
  http?: (request: Request) => Response | undefined | Promise<Response | undefined>;
} = {}) {
  const originalFetch = globalThis.fetch;
  const mockFetch: typeof fetch = async (resource, options) => {
    const url = new URL(resource instanceof Request ? resource.url : resource, location.href);
    if (
      url.origin !== location.origin ||
      !/^\/(?:graphql|auth|documents|purchases|api)(?:\/|$)/u.test(url.pathname)
    ) {
      return originalFetch(resource, options);
    }

    const request = new Request(resource, options);
    if (url.pathname !== "/graphql") {
      const response = await http?.(request);
      if (response) return response;
      if (url.pathname.startsWith("/purchases/")) return originalFetch(resource, options);
      return new Response(null, { status: 404 });
    }

    if (request.headers.get("accept") === "text/event-stream") {
      return new Response(graphqlEvents?.() ?? "event: complete\n\n", {
        headers: { "content-type": "text/event-stream" },
      });
    }

    const { query, variables } = fixtureGraphqlRequest.parse(await request.json());
    const operation = /^\s*(?:query|mutation)\s+(\w+)/u.exec(query)?.[1];
    const resolver = operation ? graphql[operation] : undefined;
    return Response.json(
      resolver
        ? { data: await resolver(variables) }
        : {
            errors: [{ message: `Storybook: no fixture for ${operation ?? "unnamed operation"}` }],
          },
    );
  };

  globalThis.fetch = mockFetch;
  return () => {
    if (globalThis.fetch === mockFetch) globalThis.fetch = originalFetch;
  };
}
