import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { expect, fn, userEvent } from "storybook/test";

import { LedgerPage, parseLedgerSearch, type LedgerSearch } from "../../src/pages/ledger";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql } from "./household-data";

const onAdd = fn();
const onUnsavedChanges = fn();

function LedgerStory({ initialFilters = {} }: { initialFilters?: Partial<LedgerSearch> }) {
  const [filters, setFilters] = useState(() => parseLedgerSearch(initialFilters));
  return (
    <StorySurface>
      <LedgerPage
        household={storyHousehold}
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

export const Mobile: Story = {
  globals: { viewport: { value: "mobile", isRotated: false } },
};

export const NarrowFilters: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "絞り込み" }));
  },
};

export const RecordedPurchasesInitial: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        PurchasesQuery: (variables) => {
          const result = householdGraphql.PurchasesQuery(variables);
          const [first, last] = result.purchases.edges;
          if (!first || !last) return result;
          const middle = {
            ...first,
            cursor: "recorded-middle",
            node: { ...first.node, id: "recorded-middle", merchant: "八百屋" },
          };
          return {
            purchases: {
              ...result.purchases,
              totalCount: 3,
              edges: [first, middle, last].map((edge) => ({
                ...edge,
                node: {
                  ...edge.node,
                  paymentAllocations: [],
                  reviewStatus: "CONFIRMED",
                  payer: { kind: "SHARED", memberId: null },
                  items: edge.node.items.map((item) => ({
                    ...item,
                    id: edge.node.id + "-item",
                    memberAllocations: [
                      {
                        memberId: storyHousehold.members[0]?.id,
                        weight: 1,
                        amountYen: item.amountYen,
                      },
                    ],
                  })),
                },
              })),
            },
          };
        },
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
