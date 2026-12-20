import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";

import type { Purchase } from "../../src/shared/api";

import { CorrectRecordedPurchaseForm } from "../../src/pages/ledger/ui/correct-recorded-purchase-form";
import { isRecord } from "../../src/shared/lib";
import { differentlyParentedCategories } from "./duplicate-category-data";
import {
  mockStoryApi,
  storyDailyCategoryId,
  storyHousehold,
  storyOtherMemberId,
  storyViewerId,
  StorySurface,
} from "./fixtures";

const purchase: Purchase = {
  id: "recorded-correction-sample",
  householdId: storyHousehold.id,
  occurredAt: "2026-01-01T00:00:00Z",
  datePrecision: "DATE_ONLY",
  reviewStatus: "CONFIRMED",
  merchant: "サンプル店",
  origin: "MANUAL",
  hasEvidence: false,
  sourceKinds: [],
  payer: { kind: "MEMBER", memberId: storyViewerId },
  paymentAllocations: [],
  correctionAmountYen: 0,
  correctionCount: 0,
  remainingRefundableAmountYen: 100,
  items: [
    {
      id: "example-item",
      name: "合成品目",
      amountYen: 100,
      remainingRefundableAmountYen: 100,
      revision: 1,
      allocations: [],
      tags: [],
      memberAllocations: [{ memberId: storyViewerId, weight: 100, amountYen: 100 }],
    },
  ],
  totalYen: 100,
  revision: 1,
  status: "POSTED",
  createdAt: "2026-01-01T00:00:00Z",
  updatedAt: "2026-01-01T00:00:00Z",
};

function CorrectionStory({
  withHistory = false,
  closed = false,
  household = storyHousehold,
}: {
  withHistory?: boolean;
  closed?: boolean;
  household?: typeof storyHousehold;
}) {
  const [open, setOpen] = useState(false);
  return (
    <StorySurface>
      <section aria-label="帳簿の会計">
        <h1>サンプル店</h1>
        <CorrectRecordedPurchaseForm
          household={household}
          purchase={
            withHistory
              ? {
                  ...purchase,
                  revision: 2,
                  recordedAdjustments: [
                    {
                      id: "adjustment",
                      occurredAt: "2026-01-01T00:00:00Z",
                      amountDeltaYen: -20,
                      reason: "訂正",
                    },
                  ],
                }
              : closed
                ? { ...purchase, status: "CLOSED" }
                : purchase
          }
          open={open}
          disabled={false}
          onOpen={() => setOpen(true)}
          onDirty={() => undefined}
          onCancel={() => setOpen(false)}
          onSaved={() => setOpen(false)}
        />
      </section>
    </StorySurface>
  );
}

const meta = {
  title: "画面/会計の訂正",
  component: CorrectionStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof CorrectionStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Recorded: Story = {
  beforeEach: () =>
    mockStoryApi({
      http: (request) =>
        new URL(request.url).pathname.endsWith("/correction-baseline")
          ? Response.json({
              revision: purchase.revision,
              payer: purchase.payer,
              totalYen: purchase.totalYen,
              memberAmounts: [{ memberId: storyViewerId, amountYen: 100 }],
            })
          : undefined,
    }),
};

export const ClosedPurchase: Story = {
  ...Recorded,
  args: { closed: true },
};

export const Detailed: Story = {
  args: { household: { ...storyHousehold, categories: differentlyParentedCategories } },
  beforeEach: () => {
    let itemsReplaced = false;
    let itemCancelled = false;
    const preview = {
      preview_id: "fixture-preview",
      expires_at: "2099-01-01T00:00:00Z",
      conflicts: [],
      changes: [
        {
          proposal_ids: ["fixture-proposal"],
          purchase_id: purchase.id,
          merchant: "サンプル店",
          before_yen: 190,
          after_yen: 210,
          before_occurred_at: purchase.occurredAt,
          after_occurred_at: purchase.occurredAt,
        },
      ],
      settlement_before: [
        { member_id: storyViewerId, display_name: "花子", amount_yen: 0, burden_yen: 100 },
      ],
      settlement_after: [
        { member_id: storyViewerId, display_name: "花子", amount_yen: 20, burden_yen: 100 },
      ],
    };
    return mockStoryApi({
      http: (request) => {
        const path = new URL(request.url).pathname;
        if (path.endsWith("/correction-baseline")) {
          return Response.json({
            revision: purchase.revision,
            payer: purchase.payer,
            totalYen: 190,
            memberAmounts: [
              { memberId: storyViewerId, amountYen: 100 },
              { memberId: storyOtherMemberId, amountYen: 90 },
            ],
            editable: {
              canCancelItems: true,
              merchant: purchase.merchant,
              occurredAt: purchase.occurredAt,
              datePrecision: "DATE_ONLY",
              items: [
                {
                  ...purchase.items[0],
                  categoryId: null,
                  quantity: { numerator: 1, denominator: 1, unit: "個" },
                },
                {
                  id: "other-item",
                  name: "別の品目",
                  categoryId: null,
                  amountYen: 90,
                  memberAllocations: [{ memberId: storyOtherMemberId, amountYen: 90, weight: 1 }],
                },
              ],
            },
          });
        }
        if (path.endsWith("/correction-draft")) {
          return request.json().then((body: unknown) => {
            if (
              typeof body === "object" &&
              body !== null &&
              "itemReplacement" in body &&
              JSON.stringify(body.itemReplacement) ===
                JSON.stringify({
                  payer: { kind: "member", member_id: storyViewerId },
                  items: [
                    {
                      item_id: "example-item",
                      name: "合成品目",
                      category_id: null,
                      amount_yen: 100,
                      quantity: { numerator: 2, denominator: 1, unit: "個" },
                      member_allocations: [{ member_id: storyViewerId, weight: 100 }],
                    },
                    {
                      item_id: "other-item",
                      name: "別の品目",
                      category_id: null,
                      amount_yen: 90,
                      member_allocations: [{ member_id: storyOtherMemberId, weight: 1 }],
                    },
                    {
                      name: "追加した品目",
                      category_id: storyDailyCategoryId,
                      amount_yen: 30,
                      member_allocations: [],
                    },
                  ],
                })
            ) {
              itemsReplaced = true;
              return Response.json({ proposalId: "fixture-proposal" });
            }
            const patch = isRecord(body) && isRecord(body.patch) ? body.patch : undefined;
            if (JSON.stringify(patch) === JSON.stringify({ cancelItemId: "other-item" })) {
              itemCancelled = true;
              return Response.json({ proposalId: "fixture-proposal" });
            }
            const edits = patch?.items;
            if (
              !Array.isArray(edits) ||
              edits.length !== 1 ||
              !isRecord(edits[0]) ||
              edits[0].id !== "example-item" ||
              edits[0].amountYen !== 120 ||
              edits[0].categoryId !== storyDailyCategoryId
            ) {
              return new Response(null, { status: 422 });
            }
            return Response.json({ proposalId: "fixture-proposal" });
          });
        }
        if (
          path.endsWith("/correction-proposals/preview") ||
          path.endsWith("/correction-proposals/apply")
        ) {
          if (itemCancelled) {
            if (path.endsWith("/correction-proposals/apply")) return undefined;
            return Response.json({
              ...preview,
              changes: preview.changes.map((entry) => ({
                ...entry,
                after_yen: 100,
                proposed: {
                  effectiveBurdenChanges: [
                    {
                      memberId: storyOtherMemberId,
                      displayName: "太郎",
                      beforeYen: 90,
                      afterYen: 0,
                    },
                  ],
                },
              })),
              settlement_after: [
                {
                  member_id: storyOtherMemberId,
                  display_name: "太郎",
                  amount_yen: 0,
                  burden_yen: 0,
                },
              ],
            });
          }
          return Response.json(
            itemsReplaced
              ? {
                  ...preview,
                  changes: preview.changes.map((change) => ({ ...change, after_yen: 220 })),
                }
              : preview,
          );
        }
        return undefined;
      },
    });
  },
};

export const WithHistory: Story = {
  args: { withHistory: true },
  beforeEach: () => {
    let previewed = false;
    return mockStoryApi({
      http: (request) => {
        const path = new URL(request.url).pathname;
        if (path.endsWith("/correction-draft")) {
          return request.json().then((body: unknown) => {
            const patch =
              typeof body === "object" && body !== null && "patch" in body ? body.patch : undefined;
            return JSON.stringify(patch) ===
              JSON.stringify({
                itemMetadata: [{ id: "example-item", name: "訂正した品目" }],
              })
              ? Response.json({ proposalId: "fixture-item-metadata" })
              : new Response(null, { status: 422 });
          });
        }
        if (
          path.endsWith("/correction-proposals/preview") ||
          path.endsWith("/correction-proposals/apply")
        ) {
          const showChanges = previewed;
          previewed = true;
          return Response.json({
            preview_id: "fixture-metadata-preview",
            expires_at: "2099-01-01T00:00:00Z",
            conflicts: [],
            changes: [
              {
                proposal_ids: ["fixture-item-metadata"],
                purchase_id: purchase.id,
                merchant: purchase.merchant,
                before_yen: 80,
                after_yen: 80,
                before_occurred_at: purchase.occurredAt,
                after_occurred_at: purchase.occurredAt,
                previous: {
                  items: [{ item_id: "example-item", name: "合成品目", category_id: null }],
                },
                proposed: {
                  items: showChanges
                    ? [{ id: "example-item", value: { name: "訂正した品目", categoryId: null } }]
                    : [],
                },
              },
            ],
            settlement_before: [],
            settlement_after: [],
          });
        }
        return path.endsWith("/correction-baseline")
          ? Response.json({
              revision: 2,
              payer: { kind: "SHARED" },
              totalYen: 80,
              memberAmounts: [
                { memberId: storyViewerId, amountYen: 47 },
                { memberId: storyOtherMemberId, amountYen: 33 },
              ],
              editable: {
                timeOnly: true,
                merchant: purchase.merchant,
                occurredAt: purchase.occurredAt,
                datePrecision: purchase.datePrecision,
                items: [{ ...purchase.items[0], categoryId: null }],
              },
            })
          : undefined;
      },
    });
  },
};
