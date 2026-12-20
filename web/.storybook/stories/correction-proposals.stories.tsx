import type { Meta, StoryObj } from "@storybook/react-vite";

import { CorrectionProposalQueue, ReviewPage } from "../../src/pages/review";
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

function CorrectionStory() {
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
        <CorrectionProposalQueue household={storyHousehold} />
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
            (row.status !== "pending" && row.status !== "stale") ||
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
      http: async (request) => {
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
        const selection = await readSelection(request);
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
      },
    });
  },
};
