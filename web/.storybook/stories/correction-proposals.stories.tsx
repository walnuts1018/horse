import type { Meta, StoryObj } from "@storybook/react-vite";

import { CorrectionProposalQueue, ReviewPage } from "../../src/pages/review";
import { canonicalRelayId, type Household } from "../../src/shared/api";
import {
  mockStoryApi,
  StorySurface,
  storyHousehold,
  storyOtherMemberId,
  storyViewerId,
} from "./fixtures";

const first = {
  id: "proposal-1",
  purchase_id: "shared-purchase",
  base_revision: 3,
  current_revision: 3,
  merchant: "駅前の店",
  reason: "レシートに記載された時刻に訂正",
  status: "pending",
  created_at: "2026-12-19T01:05:00Z",
  previous: {
    occurred_at: "2026-12-18T15:00:00Z",
    date_precision: "DATE_ONLY",
    items: [{ name: "牛乳", amount_yen: 200 }],
  },
  proposed: {
    occurredAt: "2026-12-19T01:05:00Z",
    datePrecision: "DATE_TIME",
    mcpTimePatch: { occurredAt: "2026-12-19T01:05:00Z" },
  },
};

function CorrectionStory({
  categories = storyHousehold.categories,
}: {
  categories?: Household["categories"];
}) {
  return (
    <StorySurface>
      <ReviewPage
        tabs={
          <>
            <a href="#purchases">取引</a>
            <a href="#documents">添付</a>
            <a href="#matches">一致候補</a>
            <a href="#corrections" aria-current="page">
              訂正
            </a>
          </>
        }
      >
        <CorrectionProposalQueue household={{ ...storyHousehold, categories }} />
      </ReviewPage>
    </StorySurface>
  );
}

async function readSelection(request: Request) {
  const input: unknown = await request.json();
  if (typeof input !== "object" || input === null || !("proposal_ids" in input)) return null;
  const { proposal_ids: proposalIds } = input;
  if (
    !Array.isArray(proposalIds) ||
    !proposalIds.every((value: unknown) => typeof value === "string")
  )
    return null;
  const previewId = "preview_id" in input ? input.preview_id : undefined;
  return { proposalIds, previewId };
}

const meta = {
  title: "画面/訂正提案",
  component: CorrectionStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof CorrectionStory>;

export default meta;
type Story = StoryObj<typeof meta>;
export const Corrections: Story = {
  beforeEach: () => {
    let proposals = [
      first,
      {
        ...first,
        id: "proposal-2",
        reason: "無料の品目に訂正",
        proposed: {
          occurredAt: first.proposed.occurredAt,
          datePrecision: first.proposed.datePrecision,
          items: [{ value: { name: "低脂肪乳", amountYen: 0 } }],
        },
      },
      {
        ...first,
        id: "proposal-superseded",
        merchant: "駅の売店",
        status: "superseded",
        base_revision: 2,
      },
    ];
    const originalFetch = globalThis.fetch;
    const mock: typeof fetch = async (resource, options) => {
      const url = new URL(resource instanceof Request ? resource.url : resource, location.href);
      const prefix = "/purchases/correction-proposals/";
      if (url.origin !== location.origin || !url.pathname.startsWith(prefix))
        return originalFetch(resource, options);
      switch (url.pathname.slice(prefix.length)) {
        case "list":
          return Response.json({ proposals, next_cursor: null });
        case "preview": {
          const selection = await readSelection(new Request(resource, options));
          if (!selection) return new Response(null, { status: 400 });
          const conflicts =
            selection.proposalIds.length > 1
              ? selection.proposalIds.map((proposal_id) => ({
                  proposal_id,
                  purchase_id: first.purchase_id,
                  reason: "multiple_proposals",
                }))
              : [];
          return Response.json({
            preview_id: conflicts.length ? null : "preview-1",
            expires_at: null,
            conflicts,
            changes: conflicts.length
              ? []
              : [
                  {
                    proposal_ids: selection.proposalIds,
                    purchase_id: first.purchase_id,
                    merchant: first.merchant,
                    before_yen: 200,
                    after_yen: 200,
                    before_occurred_at: first.previous.occurred_at,
                    after_occurred_at: first.proposed.occurredAt,
                  },
                ],
            settlement_before: [],
            settlement_after: [],
          });
        }
        case "apply": {
          const selection = await readSelection(new Request(resource, options));
          if (selection?.previewId !== "preview-1" || selection.proposalIds.length !== 1)
            return new Response(null, { status: 409 });
          const [approved] = selection.proposalIds;
          proposals = proposals.map((row) => ({
            ...row,
            current_revision: row.current_revision + 1,
            status: row.id === approved ? "applied" : "stale",
          }));
          return Response.json({
            preview_id: selection.previewId,
            expires_at: null,
            conflicts: [],
            changes: [],
            settlement_before: [],
            settlement_after: [],
          });
        }
        case "withdraw": {
          const input: unknown = await new Request(resource, options).json();
          if (
            typeof input !== "object" ||
            input === null ||
            !("proposal_id" in input) ||
            !("expected_base_revision" in input) ||
            !("expected_current_revision" in input) ||
            !("confirmed" in input) ||
            input.confirmed !== true
          )
            return new Response(null, { status: 400 });
          const row = proposals.find(({ id }) => id === input.proposal_id);
          if (
            !row ||
            row.status === "applied" ||
            row.base_revision !== input.expected_base_revision ||
            row.current_revision !== input.expected_current_revision
          )
            return new Response(null, { status: 409 });
          proposals = proposals.filter(({ id }) => id !== row.id);
          return Response.json({ proposal_id: row.id, status: "withdrawn" });
        }
        default:
          return new Response(null, { status: 404 });
      }
    };
    globalThis.fetch = mock;
    return () => {
      if (globalThis.fetch === mock) globalThis.fetch = originalFetch;
    };
  },
};

export const OffsettingAdjustments: Story = {
  beforeEach: () => {
    const members = [
      { kind: "MEMBER", memberId: storyViewerId, displayName: "花子" },
      { kind: "MEMBER", memberId: storyOtherMemberId, displayName: "太郎" },
    ] as const;
    const proposals = [
      { ...first, id: "swap-market", purchase_id: "market", merchant: "青果店" },
      { ...first, id: "swap-bakery", purchase_id: "bakery", merchant: "パン店" },
    ].map((row) => ({
      ...row,
      reason: "支払元と負担額を訂正",
      proposed: { mcpAdjustmentPatch: { replacementTotalYen: 200 } },
    }));
    const settlement = members.map(({ memberId, displayName }) => ({
      member_id: memberId,
      display_name: displayName,
      amount_yen: 0,
      personal_payments_yen: 200,
      burden_yen: 200,
    }));
    const changes = proposals.map((row, index) => {
      const payerBefore = index === 0 ? members[0] : members[1];
      const payerAfter = index === 0 ? members[1] : members[0];
      return {
        proposal_ids: [row.id],
        purchase_id: row.purchase_id,
        merchant: row.merchant,
        before_yen: 200,
        after_yen: 200,
        before_occurred_at: row.previous.occurred_at,
        after_occurred_at: row.previous.occurred_at,
        proposed: {
          ...row.proposed,
          effectivePayerBefore: payerBefore,
          effectivePayerAfter: payerAfter,
          effectiveBurdenChanges: [
            {
              memberId: storyViewerId,
              displayName: "花子",
              beforeYen: index === 0 ? 150 : 50,
              afterYen: index === 0 ? 50 : 150,
            },
            {
              memberId: storyOtherMemberId,
              displayName: "太郎",
              beforeYen: index === 0 ? 50 : 150,
              afterYen: index === 0 ? 150 : 50,
            },
          ],
        },
      };
    });
    const preview = {
      preview_id: "offsetting-preview",
      expires_at: null,
      conflicts: [],
      changes,
      settlement_before: settlement,
      settlement_after: settlement,
    };
    let applied = false;
    return mockStoryApi({
      http: (request) => {
        const path = new URL(request.url).pathname;
        const prefix = "/purchases/correction-proposals/";
        if (!path.startsWith(prefix)) return undefined;
        const action = path.slice(prefix.length);
        if (action === "list")
          return Response.json({
            proposals: applied
              ? proposals.map((row) => ({ ...row, status: "applied" }))
              : proposals,
            next_cursor: null,
          });
        return readSelection(request).then((selection) => {
          if (
            !selection ||
            selection.proposalIds.length !== proposals.length ||
            !proposals.every(({ id }) => selection.proposalIds.includes(id))
          )
            return new Response(null, { status: 400 });
          if (action === "preview") return Response.json(preview);
          if (action === "apply" && selection.previewId === preview.preview_id) {
            applied = true;
            return Response.json(preview);
          }
          return new Response(null, { status: 409 });
        });
      },
    });
  },
};

const dailyCategory = "0c6a45bd-2475-4015-aa83-743625bfd08e";
const foodCategory = "779a474f-8cac-4df1-a7cc-c05bf9136894";
const lunchId = "e8084f58-e46b-468f-ab7f-12bd6e79d9d2";
const drinkId = "261544ac-2b13-490d-abd8-8a8b8ec61b8a";

export const ItemMetadataAfterCancellation: Story = {
  args: {
    categories: [
      { id: canonicalRelayId("Category", dailyCategory), name: "日用品", archived: false },
      { id: canonicalRelayId("Category", foodCategory), name: "食費", archived: false },
    ],
  },
  beforeEach: () => {
    const row = {
      ...first,
      merchant: "売店",
      reason: "品目の分類を訂正",
      previous: {
        ...first.previous,
        items: [
          { item_id: lunchId, name: "昼食", category_id: dailyCategory, amount_yen: 600 },
          { item_id: drinkId, name: "飲み物", category_id: foodCategory, amount_yen: 300 },
          {
            item_id: "ab86f9ff-8499-4d45-9250-584d7653927a",
            name: "割引",
            category_id: null,
            amount_yen: -100,
          },
        ],
        recorded_adjustments: [{ amount_delta_yen: 100, reason: "割引を取消" }],
      },
      proposed: {
        itemMetadataPatch: {
          items: [
            { id: lunchId, categoryId: foodCategory },
            { id: drinkId, name: "お茶", categoryId: null },
          ],
        },
      },
    };
    const preparedItems = [
      {
        id: canonicalRelayId("PurchaseItem", drinkId),
        value: { name: "お茶", categoryId: null, amountYen: 300 },
      },
      { id: lunchId, value: { name: "昼食", categoryId: foodCategory, amountYen: 600 } },
    ];
    const preview = {
      preview_id: "item-metadata-preview",
      expires_at: null,
      conflicts: [],
      settlement_before: [],
      settlement_after: [],
      changes: [
        {
          proposal_ids: [row.id],
          purchase_id: row.purchase_id,
          merchant: row.merchant,
          before_yen: 900,
          after_yen: 900,
          before_occurred_at: row.previous.occurred_at,
          after_occurred_at: row.previous.occurred_at,
          previous: row.previous,
          proposed: { items: preparedItems },
        },
      ],
    };
    let previewed = false;
    let applied = false;
    return mockStoryApi({
      http: (request) => {
        const path = new URL(request.url).pathname;
        const prefix = "/purchases/correction-proposals/";
        if (!path.startsWith(prefix)) return undefined;
        const action = path.slice(prefix.length);
        if (action === "list")
          return Response.json({
            proposals: [{ ...row, status: applied ? "applied" : "pending" }],
            next_cursor: null,
          });
        return readSelection(request).then((selection) => {
          if (selection?.proposalIds.length !== 1 || selection.proposalIds[0] !== row.id)
            return new Response(null, { status: 400 });
          if (action === "preview") {
            if (previewed) return Response.json(preview);
            previewed = true;
            return Response.json({
              ...preview,
              changes: preview.changes.map((change) => ({
                ...change,
                proposed: { items: preparedItems.slice(0, 1) },
              })),
            });
          }
          if (action === "apply" && selection.previewId === preview.preview_id) {
            applied = true;
            return Response.json(preview);
          }
          return new Response(null, { status: 409 });
        });
      },
    });
  },
};
