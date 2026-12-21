import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { expect, fn, userEvent } from "storybook/test";

import { LedgerPage, parseLedgerSearch, type LedgerSearch } from "../../src/pages/ledger";
import { isRecord } from "../../src/shared/lib/guard";
import { differentlyParentedCategories } from "./duplicate-category-data";
import {
  mockStoryApi,
  storyHousehold,
  storyOtherMemberId,
  StorySurface,
  storyViewerId,
} from "./fixtures";
import { householdGraphql, pageConnection } from "./household-data";

const onAdd = fn();
const onUnsavedChanges = fn();

function LedgerStory({
  initialFilters = {},
  household = storyHousehold,
}: {
  initialFilters?: Partial<LedgerSearch>;
  household?: typeof storyHousehold;
}) {
  const [filters, setFilters] = useState(() => parseLedgerSearch(initialFilters));
  return (
    <StorySurface>
      <LedgerPage
        household={household}
        filters={filters}
        onFiltersChange={(updates) => setFilters((previous) => ({ ...previous, ...updates }))}
        onAdd={onAdd}
        onUnsavedChanges={onUnsavedChanges}
      />
    </StorySurface>
  );
}

const meta = {
  title: "画面/帳簿",
  component: LedgerStory,
  parameters: { layout: "fullscreen" },
  beforeEach: () => mockStoryApi({ graphql: householdGraphql }),
} satisfies Meta<typeof LedgerStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Purchases: Story = {};

export const EmptyMerchantSearch: Story = {
  args: {
    initialFilters: {
      merchantFilter: "閉店した店舗",
      spendingScope: "CONFIRMED",
      amountBasis: "effective",
      minimumAmount: "100",
    },
  },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasesQuery: (variables) => {
          const result = householdGraphql.PurchasesQuery(variables);
          if (!isRecord(variables.filter)) return result;
          const { reportingMerchant, spendingScope } = variables.filter;
          const matching = result.purchases.edges.filter(
            ({ node }) =>
              (reportingMerchant === undefined || node.merchant === reportingMerchant) &&
              (spendingScope !== "CONFIRMED" || node.reviewStatus === "CONFIRMED"),
          );
          return {
            purchases: {
              ...pageConnection(matching.map(({ node }) => node)),
              syncCursor: result.purchases.syncCursor,
            },
          };
        },
      },
    }),
};

export const CategoryFilters: Story = {
  args: { household: { ...storyHousehold, categories: differentlyParentedCategories } },
};

export const Mobile: Story = {
  globals: { viewport: { value: "mobile", isRotated: false } },
};

export const NarrowFilters: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "絞り込み" }));
  },
};

function recordedPurchases(variables: Parameters<typeof householdGraphql.PurchasesQuery>[0]) {
  const result = householdGraphql.PurchasesQuery(variables);
  const [first, last] = result.purchases.edges;
  if (!first || !last) return result;
  const middle = {
    ...first,
    cursor: "recorded-middle",
    node: { ...first.node, id: "recorded-middle", merchant: "八百屋" },
  };
  const edges = [first, middle, last].map((edge) => {
    const items = edge.node.items.map((item) => ({
      ...item,
      id: edge.node.id + "-item",
      memberAllocations: [{ memberId: storyViewerId, weight: 1, amountYen: item.amountYen }],
    }));
    return {
      ...edge,
      ...(variables.itemMode === true && { matchingItems: items }),
      node: {
        ...edge.node,
        paymentAllocations: [],
        reviewStatus: "CONFIRMED",
        payer: { kind: "SHARED", memberId: null },
        items,
      },
    };
  });
  return {
    purchases: {
      ...result.purchases,
      totalCount: edges.length,
      ...(variables.itemMode === true && {
        totalItemCount: edges.reduce((count, edge) => count + edge.node.items.length, 0),
      }),
      edges,
    },
  };
}

export const RecordedPurchasesInitial: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasesQuery: recordedPurchases,
        PurchasePaginationQuery: recordedPurchases,
      },
    }),
};

export const RecordedPurchases: Story = {
  ...RecordedPurchasesInitial,
  play: async ({ canvas }) => {
    await expect(
      canvas.queryByRole("checkbox", { name: "駅前スーパーの購入を選択" }),
    ).not.toBeInTheDocument();
    await userEvent.click(await canvas.findByRole("button", { name: "まとめて選択" }));
    await userEvent.click(await canvas.findByRole("button", { name: "範囲選択" }));
    await userEvent.click(canvas.getByRole("checkbox", { name: "駅前スーパーの購入を選択" }));
    await userEvent.click(canvas.getByRole("checkbox", { name: "ドラッグストアの購入を選択" }));
    await expect(canvas.getByRole("checkbox", { name: "八百屋の購入を選択" })).toBeChecked();
    await expect(canvas.getByText("3件を選択中")).toBeInTheDocument();
    await expect(canvas.queryByRole("button", { name: "一括変更" })).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "選択を終了" }));
    await expect(
      canvas.queryByRole("checkbox", { name: "八百屋の購入を選択" }),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "まとめて選択" }));
    await expect(canvas.getByRole("checkbox", { name: "八百屋の購入を選択" })).not.toBeChecked();
  },
};

function adjustedPurchases(variables: Parameters<typeof householdGraphql.PurchasesQuery>[0]) {
  const result = recordedPurchases(variables);
  return {
    purchases: {
      ...result.purchases,
      edges: result.purchases.edges.map((edge) =>
        edge.node.id === "story-purchase-b"
          ? {
              ...edge,
              node: {
                ...edge.node,
                merchant: "合成カフェ",
                totalYen: 1116,
                recordedAdjustments: [
                  {
                    id: "adjustment-original",
                    occurredAt: edge.node.occurredAt,
                    amountDeltaYen: -1116,
                    reason: "負担の訂正",
                  },
                  {
                    id: "adjustment-replacement",
                    occurredAt: edge.node.occurredAt,
                    amountDeltaYen: 1116,
                    reason: "負担の訂正",
                  },
                ],
                effectiveSettlement: {
                  payer: { kind: "MEMBER", memberId: storyOtherMemberId },
                  totalYen: 1116,
                  memberAmounts: [{ memberId: storyOtherMemberId, amountYen: 1116 }],
                },
                items: edge.node.items.map((item) => ({
                  ...item,
                  amountYen: 1116,
                  memberAllocations: [
                    { memberId: storyViewerId, weight: 1, amountYen: 372 },
                    { memberId: storyOtherMemberId, weight: 2, amountYen: 744 },
                  ],
                })),
              },
            }
          : edge,
      ),
    },
  };
}

export const AdjustedPurchases: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasesQuery: adjustedPurchases,
        PurchasePaginationQuery: adjustedPurchases,
      },
      http: (request) => {
        const { pathname } = new URL(request.url);
        if (pathname === "/purchases/story-purchase-b/memo") {
          return Response.json({ text: "", revision: 0, editable: true, maxLength: 16_000 });
        }
        if (pathname === "/purchases/story-purchase-b/evidence") {
          return Response.json({ evidence: [] });
        }
        return new Response(null, { status: 404 });
      },
    }),
};

export const EvidenceDetail: Story = {
  args: { initialFilters: { purchaseId: "story-purchase-b" } },
  beforeEach: () => {
    let memo = {
      text: "購入メモの1行目\n購入メモの2行目",
      revision: 1,
      maxLength: 16000,
      editable: true,
    };
    let rationale = { text: "店舗名と金額が一致", revision: 0 };
    return mockStoryApi({
      graphql: householdGraphql,
      http: async (request) => {
        const { pathname } = new URL(request.url);
        if (pathname === "/purchases/story-purchase-b/memo") {
          return Response.json({ text: "", revision: 0, editable: true, maxLength: 16_000 });
        }
        if (pathname === "/purchases/story-purchase-b/evidence") {
          return Response.json({
            evidence: [
              {
                documentId: "story-evidence-memo",
                linkId: "story-evidence-link",
                sourceKind: "receipt",
                mimeType: "text/plain",
                inline: { kind: "text", text: "保存元のメモ" },
                memo,
                rationale,
                observation: { rationale: "店舗名と金額が一致" },
              },
              {
                documentId: "story-evidence-legacy",
                sourceKind: "card",
                mimeType: "text/plain",
              },
            ],
          });
        }
        if (pathname === "/documents/story-evidence-legacy/content") {
          return new Response("保存した明細テキスト\nこちらは旧形式", {
            headers: { "Content-Type": "text/plain; charset=utf-8" },
          });
        }
        if (request.method === "PUT" && pathname === "/documents/story-evidence-memo/memo") {
          const { text, expectedRevision } = await request.json();
          if (expectedRevision !== memo.revision) return new Response(null, { status: 409 });
          memo = { ...memo, text, revision: memo.revision + 1 };
          return Response.json(memo);
        }
        if (
          request.method === "PUT" &&
          pathname === "/purchases/story-purchase-b/evidence/story-evidence-link/rationale"
        ) {
          const { text, expectedRevision } = await request.json();
          if (expectedRevision !== rationale.revision) return new Response(null, { status: 409 });
          rationale = { text, revision: rationale.revision + 1 };
          return Response.json(rationale);
        }
        return new Response(null, { status: 404 });
      },
    });
  },
};

export const PurchaseMemoOnly: Story = {
  args: { initialFilters: { purchaseId: "story-purchase-a" } },
  beforeEach: () => {
    let memo = { text: "", revision: 0, editable: true, maxLength: 16_000 };
    return mockStoryApi({
      graphql: householdGraphql,
      http: async (request) => {
        const { pathname } = new URL(request.url);
        if (pathname === "/purchases/story-purchase-a/evidence")
          return Response.json({ evidence: [] });
        if (pathname === "/purchases/story-purchase-a/memo") {
          if (request.method === "PUT") {
            const { text, expectedRevision } = await request.json();
            if (expectedRevision !== memo.revision) return new Response(null, { status: 409 });
            memo = { ...memo, text, revision: memo.revision + 1 };
          }
          return Response.json(memo);
        }
        return new Response(null, { status: 404 });
      },
    });
  },
};

const receiptEvidenceStory = (count: number): Story => ({
  args: { initialFilters: { purchaseId: "story-purchase-a" } },
  beforeEach: () =>
    mockStoryApi({
      graphql: householdGraphql,
      http: (request) => {
        const { pathname } = new URL(request.url);
        if (pathname === "/purchases/story-purchase-a/memo") {
          return Response.json({ text: "", revision: 0, editable: true, maxLength: 16_000 });
        }
        if (pathname === "/purchases/story-purchase-a/evidence") {
          return Response.json({
            evidence: Array.from({ length: count }, (_, index) => ({
              documentId: `fixture-receipt-${index + 1}`,
              sourceKind: "receipt",
              mimeType: "image/png",
              filename: `レシート${index + 1}.png`,
              memo: { text: "画像の注記", revision: 1, editable: true, maxLength: 16_000 },
            })),
          });
        }
        return new Response(null, { status: 404 });
      },
    }),
});

export const OneReceiptImage = receiptEvidenceStory(1);
export const MultipleReceiptImages = receiptEvidenceStory(2);

const directPurchaseId = "story-purchase-a";

export const DirectPurchase: Story = {
  args: { initialFilters: { purchaseId: directPurchaseId, search: "牛乳" } },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchaseByIdQuery: ({ id }) => ({
          node:
            householdGraphql.PurchasesQuery({}).purchases.edges.find(({ node }) => node.id === id)
              ?.node ?? null,
        }),
      },
    }),
};

export const UnavailableDirectPurchase: Story = {
  args: { initialFilters: { purchaseId: directPurchaseId, search: "牛乳" } },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchaseByIdQuery: () => ({ node: null }),
      },
    }),
};

export const LegacyItemEditing: Story = {
  args: { initialFilters: { viewMode: "items" } },
  beforeEach: () => {
    delete document.body.dataset.legacyItemSends;
    let saves = 0;
    return mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasePaginationQuery: householdGraphql.PurchasesQuery,
        SavePurchaseItemEditsMutation: async () => {
          saves += 1;
          document.body.dataset.legacyItemSends = String(saves);
          await new Promise<void>((resolve) => {
            window.addEventListener("horse:legacy-edit-response", () => resolve(), { once: true });
          });
          return {
            savePurchaseItemEdits: {
              __typename: "SavePurchaseItemEditsUserError",
              code: "CONFLICT",
              message: "別の端末で変更されました",
            },
          };
        },
      },
    });
  },
};
