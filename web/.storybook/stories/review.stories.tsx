import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { fn } from "storybook/test";

import type { Purchase } from "../../src/shared/api";

import { EditPendingPurchaseForm } from "../../src/pages/ledger";
import { PurchaseReviewQueueView, ReviewPage } from "../../src/pages/review";
import {
  mockStoryApi,
  storyHousehold,
  storyOtherMemberId,
  storyViewerId,
  StorySurface,
} from "./fixtures";

const purchase = (id: string, merchant: string, totalYen: number): Purchase => ({
  id,
  householdId: storyHousehold.id,
  occurredAt: "2026-12-04T02:23:00Z",
  datePrecision: "DATE_TIME",
  reviewStatus: "PENDING",
  merchant,
  origin: "AI",
  hasEvidence: false,
  sourceKinds: [],
  payer: { kind: "MEMBER", memberId: storyViewerId },
  paymentAllocations: [],
  correctionAmountYen: 0,
  correctionCount: 0,
  remainingRefundableAmountYen: 0,
  totalYen,
  revision: 1,
  status: "DRAFT",
  createdAt: "2026-12-04T02:23:00Z",
  updatedAt: "2026-12-04T02:23:00Z",
  items: [
    {
      id: `${id}-item`,
      name: "お米",
      amountYen: totalYen,
      remainingRefundableAmountYen: totalYen,
      revision: 1,
      tags: [],
      allocations: [],
      memberAllocations: [
        { memberId: storyViewerId, weight: 1, amountYen: totalYen / 2 },
        { memberId: storyOtherMemberId, weight: 1, amountYen: totalYen / 2 },
      ],
    },
  ],
});

function ReviewStory({ empty = false }: { empty?: boolean }) {
  const rows = [purchase("small", "駅前店", 80), purchase("large", "中央市場", 4000)];
  const [records, setRecords] = useState<Purchase[]>(empty ? [] : rows);
  return (
    <StorySurface>
      <ReviewPage
        tabs={
          <>
            <a href="#purchases" aria-current="page">
              取引
            </a>
            <a href="#attachments">添付</a>
            <a href="#matches">一致候補</a>
          </>
        }
      >
        <PurchaseReviewQueueView
          household={storyHousehold}
          purchases={records}
          onUnsavedChanges={fn()}
          readAttachments={async () => []}
          renderEditor={(options) => (
            <EditPendingPurchaseForm {...options} household={storyHousehold} />
          )}
          review={async ({ purchaseId, decision, expectedRevision }) => {
            setRecords((current) =>
              decision === "REOPEN"
                ? [
                    ...current,
                    {
                      ...rows.find(({ id }) => id === purchaseId)!,
                      revision: expectedRevision + 1,
                    },
                  ]
                : current.filter(({ id }) => id !== purchaseId),
            );
          }}
          refresh={fn()}
          loading={false}
          refreshError=""
        />
      </ReviewPage>
    </StorySurface>
  );
}

const meta = {
  title: "画面/確認",
  component: ReviewStory,
  parameters: { layout: "fullscreen" },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ReviewBatchMutation: () => ({
          confirmPurchaseBatch: {
            __typename: "BatchReviewSuccess",
            count: 2,
            totalYen: 4080,
            sharedBeforeYen: 0,
            sharedAfterYen: 0,
            lines: [
              { memberId: storyViewerId, beforeYen: 0, afterYen: 2040 },
              { memberId: storyOtherMemberId, beforeYen: 0, afterYen: -2040 },
            ],
          },
        }),
      },
    }),
} satisfies Meta<typeof ReviewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Mobile: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
};

export const Estimate: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
};

export const Completed: Story = { args: { empty: true } };
