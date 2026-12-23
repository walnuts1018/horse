import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import type { Purchase } from "../../src/shared/api";

import {
  EditPendingPurchaseForm,
  ObservationReviewQueue,
  readPurchaseEvidence,
} from "../../src/pages/ledger";
import { PurchaseReviewQueue, PurchaseReviewQueueView, ReviewPage } from "../../src/pages/review";
import { isRecord } from "../../src/shared/lib/guard";
import { SwipeTabPanel } from "../../src/shared/ui/swipe-tab-panel";
import {
  mockStoryApi,
  storyHousehold,
  storyOtherMemberId,
  storyViewerId,
  StorySurface,
} from "./fixtures";
import { householdGraphql, pageConnection } from "./household-data";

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

function ReviewStory({
  empty = false,
  initiallyDeleted = false,
  withEvidence = false,
  missingPayer = false,
  firstPageOnly = false,
  withFormerBurden = false,
  withMeasures = false,
  withExternalReopen = false,
}: {
  empty?: boolean;
  initiallyDeleted?: boolean;
  withEvidence?: boolean;
  missingPayer?: boolean;
  firstPageOnly?: boolean;
  withFormerBurden?: boolean;
  withMeasures?: boolean;
  withExternalReopen?: boolean;
}) {
  const [records, setRecords] = useState<Purchase[]>(() => {
    if (empty) return [];
    const large = purchase("large", "中央市場", 4000);
    large.hasEvidence = withEvidence;
    if (withMeasures) {
      large.items = large.items.map((item) => ({
        ...item,
        quantityNumerator: "1",
        quantityDenominator: "2",
        quantityUnit: "kg",
        printedUnitPriceYen: 250,
        printedUnitPriceQuantityNumerator: "1",
        printedUnitPriceQuantityDenominator: "1",
        printedUnitPriceUnit: "kg",
      }));
    }
    if (missingPayer) large.payer = null;
    if (initiallyDeleted) {
      large.reviewStatus = "DELETED";
      large.revision = 2;
    }
    return [purchase("small", "駅前店", 80), large];
  });
  const household = withFormerBurden
    ? {
        ...storyHousehold,
        members: storyHousehold.members.filter(({ id }) => id === storyViewerId),
      }
    : storyHousehold;
  return (
    <StorySurface>
      {withExternalReopen && (
        <button
          type="button"
          onClick={() =>
            setRecords((current) =>
              current.map((row) =>
                row.id === "large" ? { ...row, merchant: "再確認する中央市場", revision: 3 } : row,
              ),
            )
          }
        >
          別の端末で未確認に戻す
        </button>
      )}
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
          household={household}
          purchases={records}
          deleted={records.filter(({ reviewStatus }) => reviewStatus === "DELETED")}
          onUnsavedChanges={fn()}
          readAttachments={withEvidence ? readPurchaseEvidence : async () => []}
          renderEditor={(options) => <EditPendingPurchaseForm {...options} household={household} />}
          review={async ({ purchaseId, decision, expectedRevision }) => {
            const selected = records.find(({ id }) => id === purchaseId);
            if (selected?.revision !== expectedRevision) throw new Error("取引が更新されました。");
            if (withExternalReopen && decision === "CONFIRM" && selected.revision === 1) return;
            const statuses = {
              CONFIRM: "CONFIRMED",
              REJECT: "REJECTED",
              DELETE: "DELETED",
              REOPEN: "PENDING",
            } as const;
            setRecords((current) =>
              current.map((row) =>
                row.id === purchaseId
                  ? { ...row, revision: expectedRevision + 1, reviewStatus: statuses[decision] }
                  : row,
              ),
            );
          }}
          refresh={fn()}
          loading={false}
          hasMore={firstPageOnly}
          totalCount={firstPageOnly ? 124 : undefined}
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
  beforeEach: ({ parameters }) => {
    let disconnected = false;
    const streams = new Set<ReadableStreamDefaultController<Uint8Array>>();
    let release!: () => void;
    const delayed = new Promise<void>((resolve) => {
      release = resolve;
    });
    const disconnect = () => {
      disconnected = true;
      for (const stream of streams) {
        stream.enqueue(
          new TextEncoder().encode(
            'event: next\ndata: {"errors":[{"message":"Temporary stream failure"}]}\n\n',
          ),
        );
        stream.close();
      }
      streams.clear();
    };
    if (parameters.reconnect) {
      window.addEventListener("horse:review-disconnect", disconnect);
      window.addEventListener("horse:review-release", release);
    }
    const purchasesAfterResume = async (variables: Record<string, unknown>) => {
      const query = householdGraphql.PurchasesQuery(variables);
      if (!disconnected) return query;
      window.dispatchEvent(new Event("horse:review-refetch"));
      await delayed;
      return {
        purchases: {
          ...query.purchases,
          edges: query.purchases.edges.map((edge) =>
            Object.assign(edge, { node: Object.assign(edge.node, { merchant: "復帰後の店" }) }),
          ),
        },
      };
    };
    const restore = mockStoryApi({
      ...(parameters.reconnect && {
        graphqlEvents: () =>
          new ReadableStream<Uint8Array>({
            start(controller) {
              streams.add(controller);
            },
          }),
      }),
      graphql: {
        ...(parameters.reconnect && {
          PurchasesQuery: purchasesAfterResume,
          PurchasePaginationQuery: purchasesAfterResume,
        }),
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
    });
    return () => {
      restore();
      window.removeEventListener("horse:review-disconnect", disconnect);
      window.removeEventListener("horse:review-release", release);
      for (const stream of streams) stream.close();
      release();
    };
  },
} satisfies Meta<typeof ReviewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Mobile: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
};

export const ExternalReopen: Story = { args: { withExternalReopen: true } };

export const Estimate: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
};

export const Completed: Story = { args: { empty: true } };

export const Reconnect: Story = {
  parameters: { reconnect: true },
  render: () => (
    <StorySurface>
      <ReviewPage tabs={null}>
        <PurchaseReviewQueue
          household={storyHousehold}
          onUnsavedChanges={fn()}
          readAttachments={async () => []}
          renderEditor={() => null}
          review={fn()}
        />
      </ReviewPage>
    </StorySurface>
  ),
};

export const MissingPayer: Story = { args: { missingPayer: true } };

export const WithDeleted: Story = { args: { initiallyDeleted: true } };

export const WithEvidence: Story = { args: { withEvidence: true } };

function savePendingItem(matches: (value: Record<string, unknown>) => boolean) {
  return ({ input }: Record<string, unknown>) => {
    const items = isRecord(input) && Array.isArray(input.items) ? input.items : [];
    const row = items[0];
    const valid =
      isRecord(input) &&
      input.purchaseId === "large" &&
      items.length === 1 &&
      isRecord(row) &&
      row.id === "large-item" &&
      isRecord(row.value) &&
      matches(row.value);
    return {
      editPendingPurchase: valid
        ? {
            __typename: "CreatePurchaseSuccess",
            result: { id: "large", revision: 2 },
          }
        : {
            __typename: "CreatePurchaseUserError",
            code: "BAD_INPUT",
            message: "品目の変更内容が一致していません。",
          },
    };
  };
}

export const WithFormerBurden: Story = {
  args: { withFormerBurden: true },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        EditPendingPurchaseMutation: savePendingItem(({ memberAllocations }) => {
          if (!Array.isArray(memberAllocations) || memberAllocations.length !== 1) return false;
          const [row] = memberAllocations;
          return isRecord(row) && row.memberId === storyViewerId && row.weight === 2;
        }),
      },
    }),
};

export const WithEditableMeasures: Story = {
  args: { withMeasures: true },
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        EditPendingPurchaseMutation: savePendingItem(
          ({ quantity, printedUnitPrice }) =>
            isRecord(quantity) &&
            quantity.numerator === "5" &&
            quantity.denominator === "4" &&
            quantity.unit === "kg" &&
            printedUnitPrice === null,
        ),
      },
    }),
};

export const WithEditableMemo: Story = {
  args: { withEvidence: true },
  beforeEach: () =>
    mockStoryApi({
      http: (request) => {
        if (new URL(request.url).pathname !== "/documents/note/memo" || request.method !== "PUT")
          return undefined;
        return request.json().then((input: unknown) => {
          if (
            !input ||
            typeof input !== "object" ||
            !("expectedRevision" in input) ||
            !("text" in input) ||
            typeof input.text !== "string"
          )
            return new Response(null, { status: 400 });
          if (input.expectedRevision !== 2) return new Response(null, { status: 409 });
          return Response.json({
            text: input.text,
            revision: 3,
            editable: true,
            maxLength: 16_000,
          });
        });
      },
    }),
};

const swipeTabs = ["取引", "添付", "一致候補", "訂正"] as const;

function SwitchableReviewStory() {
  const [active, setActive] = useState<(typeof swipeTabs)[number]>("取引");
  return (
    <StorySurface>
      <ReviewPage
        tabs={swipeTabs.map((tab) => (
          <a
            key={tab}
            href={`#${tab}`}
            aria-current={tab === active ? "page" : undefined}
            onClick={(event) => {
              event.preventDefault();
              setActive(tab);
            }}
          >
            {tab}
          </a>
        ))}
      >
        <SwipeTabPanel tabs={swipeTabs} activeTab={active} onTabChange={setActive}>
          <h2>{active}の内容</h2>
        </SwipeTabPanel>
      </ReviewPage>
    </StorySurface>
  );
}

export const Swipeable: Story = {
  render: () => <SwitchableReviewStory />,
};

export const FirstPageOnly: Story = { args: { firstPageOnly: true } };

export const LinkStatementLine: Story = {
  name: "明細を会計に紐付け",
  globals: { viewport: { value: "mobile", isRotated: false } },
  render: () => (
    <StorySurface>
      <ReviewPage tabs={<span>明細</span>}>
        <ObservationReviewQueue household={storyHousehold} onUnsavedChanges={fn()} />
      </ReviewPage>
    </StorySurface>
  ),
  beforeEach: () => {
    const documentId = "00000000-0000-0000-0000-000000000085";
    const sourceReference = "mcp:00000000-0000-0000-0000-000000000086";
    const observation = {
      __typename: "UnmatchedObservation",
      id: "story-unmatched-line",
      documentId,
      sourceReference,
      sourceKind: "BANK",
      merchant: "駅前書店",
      occurredAt: null,
      occurredOn: "2026-12-12",
      reportedAmountYen: 0,
      orderId: "",
      transactionId: "",
      ignored: false,
    };
    let linked = false;
    let failedOnce = false;
    const observationPage = () => ({
      unmatchedObservations: pageConnection(linked ? [] : [observation]),
    });
    return mockStoryApi({
      graphql: {
        ...householdGraphql,
        UnmatchedObservationsQuery: observationPage,
        UnmatchedObservationsPaginationQuery: observationPage,
        PurchaseHistoryQuery: (variables) => {
          const result = householdGraphql.PurchaseHistoryQuery(variables);
          const purchases = result.purchases;
          return {
            purchases: {
              ...purchases,
              edges: purchases.edges.map((edge) => ({
                ...edge,
                node: { ...edge.node, merchant: edge.node.merchant.repeat(24) },
              })),
              pageInfo: {
                ...purchases.pageInfo,
                hasNextPage: purchases.edges.length > 0 && !variables.after,
              },
            },
          };
        },
      },
      http: async (request) => {
        const { pathname } = new URL(request.url);
        if (pathname === `/documents/${documentId}/matches`) {
          return Response.json({ observations: [{ sourceReference, matches: [] }] });
        }
        if (pathname === "/purchases/story-purchase-b/evidence" && request.method === "POST") {
          const input: unknown = await request.json();
          if (
            !isRecord(input) ||
            !Array.isArray(input.sources) ||
            input.sources.length !== 1 ||
            input.sources[0]?.documentId !== documentId ||
            input.sources[0]?.sourceReference !== sourceReference
          ) {
            return new Response(null, { status: 400 });
          }
          if (!failedOnce) {
            failedOnce = true;
            return new Response(null, { status: 503 });
          }
          linked = true;
          return new Response(null, { status: 204 });
        }
      },
    });
  },
};

export const ExcludeStatementLine: Story = {
  name: "明細の除外・復元と照合解除",
  globals: { viewport: { value: "mobile", isRotated: false } },
  render: () => (
    <StorySurface>
      <ReviewPage
        tabs={
          <a href="#matches" aria-current="page">
            一致候補
          </a>
        }
      >
        <ObservationReviewQueue household={storyHousehold} onUnsavedChanges={fn()} />
      </ReviewPage>
    </StorySurface>
  ),
  beforeEach: () => {
    let ignored = false;
    let linked = true;
    const documentId = "00000000-0000-0000-0000-000000000081";
    const id = "00000000-0000-0000-0000-000000000082";
    const version = `${documentId}:${id}`;
    const merchant = "駅前書店";
    const occurredAt = "2026-12-12T05:00:00Z";
    const linkedId = "00000000-0000-0000-0000-000000000083";
    const purchaseId = "00000000-0000-0000-0000-000000000084";
    let linkedVersion = `${linkedId}:${purchaseId}`;
    let updatedBeforeUnlink = false;
    let excludedVersion = version;
    let restoreAttempts = 0;
    const linkedMerchant = "中央薬局";
    const observation = () => {
      const entries = [
        ...(!ignored ? [{ id, merchant, reference: "line-1" }] : []),
        ...(!linked ? [{ id: linkedId, merchant: linkedMerchant, reference: "line-2" }] : []),
      ];
      return {
        unmatchedObservations: {
          totalCount: entries.length,
          pageInfo: { endCursor: entries.at(-1)?.id ?? null, hasNextPage: false },
          edges: entries.map((entry) => ({
            cursor: entry.id,
            node: {
              __typename: "UnmatchedObservation",
              id: entry.id,
              documentId,
              sourceReference: entry.reference,
              sourceKind: "CARD",
              merchant: entry.merchant,
              occurredAt,
              occurredOn: null,
              reportedAmountYen: 980,
              orderId: "",
              transactionId: "",
              ignored: false,
            },
          })),
        },
      };
    };
    const stored = {
      observation_id: id,
      version,
      merchant,
      occurred_at: occurredAt,
      occurred_on: null,
      amount_yen: 980,
    };
    const endpoint = `/purchases/observation-review/${storyHousehold.id}`;
    return mockStoryApi({
      graphql: {
        ...householdGraphql,
        UnmatchedObservationsQuery: observation,
        UnmatchedObservationsPaginationQuery: observation,
      },
      http: (request) => {
        const { pathname, searchParams } = new URL(request.url);
        if (pathname === endpoint && searchParams.get("state") === "ignored") {
          return Response.json({
            observations: ignored
              ? [
                  {
                    ...stored,
                    version: excludedVersion,
                    linked_entity_id: null,
                    linked_entity_kind: null,
                    linked_purchase_merchant: null,
                    ignore_reason: "購入対象外",
                  },
                ]
              : [],
            next_cursor: null,
          });
        }
        if (pathname === endpoint && searchParams.get("state") === "linked") {
          return Response.json({
            observations: linked
              ? [
                  {
                    ...stored,
                    observation_id: linkedId,
                    version: linkedVersion,
                    merchant: linkedMerchant,
                    linked_entity_kind: "purchase",
                    linked_entity_id: purchaseId,
                    linked_purchase_merchant: "会計の中央薬局",
                    ignore_reason: null,
                  },
                ]
              : [],
            next_cursor: null,
          });
        }
        if (pathname === endpoint && request.method === "POST") {
          return request.json().then((input: unknown) => {
            if (
              !isRecord(input) ||
              !linked ||
              input.observation_id !== linkedId ||
              input.purchase_id !== purchaseId ||
              input.expected_version !== linkedVersion
            ) {
              return new Response(null, { status: 409 });
            }
            if (!updatedBeforeUnlink) {
              updatedBeforeUnlink = true;
              linkedVersion += ":2";
              return new Response(null, { status: 409 });
            }
            linked = false;
            return Response.json({ observation_id: linkedId, state: "unmatched" });
          });
        }
        if (pathname === endpoint + "/restore" && request.method === "POST") {
          return request.json().then((input: unknown) => {
            if (
              !isRecord(input) ||
              !ignored ||
              input.observation_id !== id ||
              input.expected_version !== excludedVersion
            ) {
              return new Response(null, { status: 409 });
            }
            restoreAttempts += 1;
            if (restoreAttempts === 1) return new Response(null, { status: 503 });
            if (restoreAttempts === 2) {
              excludedVersion = id + ":" + linkedId;
              return new Response(null, { status: 409 });
            }
            ignored = false;
            return Response.json({ ...stored, state: "unmatched", ignore_reason: null });
          });
        }
        if (pathname !== endpoint + "/ignore" || request.method !== "POST") return undefined;
        return request.json().then((input: unknown) => {
          if (!isRecord(input) || ignored) return new Response(null, { status: 409 });
          if (
            input.action === "preview" &&
            input.document_id === documentId &&
            input.source_reference === "line-1"
          ) {
            return Response.json(stored);
          }
          if (
            input.action === "apply" &&
            input.observation_id === id &&
            input.expected_version === version &&
            input.reason === "購入対象外"
          ) {
            ignored = true;
            excludedVersion = id + ":" + purchaseId;
            return Response.json({ ...stored, version: excludedVersion });
          }
          return new Response(null, { status: 400 });
        });
      },
    });
  },
};

export const FilterPendingImpact: Story = {
  name: "絞り込んだ未確認全件の精算影響",
  globals: { viewport: { value: "mobile", isRotated: false } },
  beforeEach: () =>
    mockStoryApi({
      graphql: householdGraphql,
      http: async (request) => {
        if (new URL(request.url).pathname !== `/purchases/pending-summary/${storyHousehold.id}`)
          return undefined;
        const criteria: unknown = await request.json();
        if (
          request.method !== "POST" ||
          !isRecord(criteria) ||
          criteria.merchant !== "中央市場" ||
          criteria.source_kind !== "card" ||
          criteria.minimum_amount_yen !== 1000
        ) {
          return new Response(null, { status: 400 });
        }
        return Response.json({
          count: 22,
          total_yen: 42000,
          unknown_payer_yen: 500,
          missing_burden_count: 3,
          known_payer_effect: {
            members: [{ member_id: storyViewerId, member_name: "太郎", net_yen: 22000 }],
            shared_carry_yen: -800,
          },
        });
      },
    }),
  play: async ({ canvas, canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "精算影響を確認" }));
    const dialog = within(await page.findByRole("dialog", { name: "未確認の精算影響" }));
    await userEvent.type(dialog.getByLabelText("店名"), "中央市場");
    await userEvent.selectOptions(dialog.getByLabelText("入力元"), "card");
    await userEvent.type(dialog.getByLabelText("下限額(円)"), "1000");
    await userEvent.click(dialog.getByRole("button", { name: "一致する全件を計算" }));
    const summary = within(await dialog.findByRole("region", { name: "精算影響の計算結果" }));
    await expect(summary.getByText(/22件/)).toBeVisible();
    await expect(summary.getByText("太郎")).toBeVisible();
    await expect(summary.getByText("支払い元未確認の金額")).toBeVisible();
    await expect(summary.getByText("3件")).toBeVisible();
  },
};
