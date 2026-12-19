import type { Meta, StoryObj } from "@storybook/react-vite";

import { CorrectionProposalQueue, ReviewPage } from "../../src/pages/review";
import { StorySurface, storyHousehold } from "./fixtures";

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
    items: [{ value: { name: "牛乳", amountYen: 200 } }],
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

const meta = {
  title: "画面/訂正提案",
  component: CorrectionStory,
  parameters: { layout: "fullscreen" },
  beforeEach: () => {
    let proposals = [
      first,
      {
        ...first,
        id: "proposal-2",
        reason: "明細の表記を訂正",
        proposed: {
          ...first.proposed,
          items: [{ value: { name: "低脂肪乳", amountYen: 200 } }],
        },
      },
    ];
    const originalFetch = globalThis.fetch;
    const mock: typeof fetch = async (resource, options) => {
      const url = new URL(resource instanceof Request ? resource.url : resource, location.href);
      if (
        url.origin !== location.origin ||
        !url.pathname.startsWith("/purchases/correction-proposals/")
      )
        return originalFetch(resource, options);
      switch (url.pathname.split("/").at(-1)) {
        case "list":
          return Response.json({ proposals, next_cursor: null });
        case "preview": {
          const input = JSON.parse(String(options?.body ?? "{}")) as { proposal_ids: string[] };
          const conflicts =
            input.proposal_ids.length > 1
              ? input.proposal_ids.map((proposal_id) => ({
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
                    proposal_ids: input.proposal_ids,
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
          const input = JSON.parse(String(options?.body ?? "{}")) as {
            proposal_ids: string[];
            preview_id: string;
          };
          if (input.preview_id !== "preview-1" || input.proposal_ids.length !== 1)
            return new Response(null, { status: 409 });
          const [approved] = input.proposal_ids;
          proposals = proposals.map((row) => ({
            ...row,
            status: row.id === approved ? "applied" : "stale",
          }));
          return Response.json({
            preview_id: input.preview_id,
            expires_at: null,
            conflicts: [],
            changes: [],
            settlement_before: [],
            settlement_after: [],
          });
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
} satisfies Meta<typeof CorrectionStory>;

export default meta;
type Story = StoryObj<typeof meta>;
export const Corrections: Story = {};
