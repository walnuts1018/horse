import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState, type ComponentProps } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { PurchaseCreatePage } from "../../src/pages/purchase-create";
import { japanMonth, listPurchaseOutbox, savePurchaseDraft } from "../../src/shared/lib";
import { isRecord } from "../../src/shared/lib/guard";
import { similarNamedCategories } from "./duplicate-category-data";
import {
  mockStoryApi,
  storyFoodCategoryId,
  storyHousehold,
  storyOtherMemberId,
  storyViewerId,
  StorySurface,
} from "./fixtures";
import { householdGraphql } from "./household-data";

const purchaseGraphql = {
  ...householdGraphql,
  MemberAllocationDefaultsQuery: () => ({
    memberAllocationDefaults: [
      { memberId: storyViewerId, weight: 2 },
      { memberId: storyOtherMemberId, weight: 3 },
    ],
  }),
};

const meta = {
  title: "画面/買い物を追加",
  component: PurchaseCreatePage,
  args: {
    household: { ...storyHousehold, id: "story-purchase-create" },
    memberId: storyViewerId,
    onBack: fn(),
    onQueued: fn(),
    onUnsavedChanges: fn(),
  },
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <StorySurface>
        <Story />
      </StorySurface>
    ),
  ],
  beforeEach: () => mockStoryApi({ graphql: purchaseGraphql }),
} satisfies Meta<typeof PurchaseCreatePage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Entry: Story = {};

export const LongPayerName: Story = {
  beforeEach: () =>
    mockStoryApi({
      graphql: purchaseGraphql,
      http: (request) =>
        new URL(request.url).pathname === "/purchases/category-colors/story-long-payer-name"
          ? Response.json({ colors: [] })
          : undefined,
    }),
  args: {
    household: {
      ...storyHousehold,
      id: "story-long-payer-name",
      members: storyHousehold.members.map((member, index) =>
        index === 0 ? { ...member, displayName: "HouseholdMember".repeat(8) } : member,
      ),
    },
  },
};

const filledHousehold = { ...storyHousehold, id: "story-purchase-filled" };

export const Filled: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  args: { household: filledHousehold },
  beforeEach: async () => {
    await savePurchaseDraft(storyViewerId, filledHousehold.id, {
      merchant: "駅前スーパー",
      occurredAt: `${japanMonth(new Date())}-06T17:00`,
      recording: { payer: { kind: "SHARED" } },
      itemName: "",
      itemAmount: "",
      categoryId: storyFoodCategoryId,
      items: [
        {
          key: "story-item-milk",
          name: "牛乳",
          amount: "228",
          categoryId: storyFoodCategoryId,
          allocations: [],
        },
        {
          key: "story-item-bread",
          name: "食パン",
          amount: "198",
          categoryId: storyFoodCategoryId,
          allocations: [],
          memberAllocations: [{ memberId: storyViewerId, weight: 1 }],
        },
      ],
    });
    return mockStoryApi({
      graphql: purchaseGraphql,
      http: async (request) => {
        if (
          new URL(request.url).pathname !== `/purchases/duplicate-candidates/${filledHousehold.id}`
        )
          return undefined;
        const input: unknown = await request.json();
        if (!isRecord(input) || input.merchant !== "駅前スーパー" || input.amount_yen !== 426) {
          return Response.json({}, { status: 400 });
        }
        return Response.json({
          candidates: [
            {
              uuid: "fixture-duplicate-purchase",
              kind: "purchase",
              document_uuid: null,
              occurred_at: "2026-12-06T08:00:00Z",
              merchant: "駅前スーパー",
              amount_yen: 426,
              date_difference_days: 0,
              amount_difference_yen: 0,
              review_status: "confirmed",
              item_count: 1,
              items: [{ id: "fixture-item", name: "登録済みのパン", amount_yen: 426 }],
              evidence: [],
            },
          ],
        });
      },
    });
  },
  play: async ({ canvas, canvasElement, args }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(await canvas.findByDisplayValue("駅前スーパー")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "重複を確認" }));
    const dialog = within(await page.findByRole("dialog", { name: "重複候補" }));
    await expect(dialog.getByLabelText("金額")).toHaveValue("426");
    await userEvent.click(dialog.getByRole("button", { name: "候補を検索" }));
    await userEvent.click(await dialog.findByText("品目1件", { exact: true }));
    await expect(dialog.getByText("登録済みのパン")).toBeVisible();
    await userEvent.clear(dialog.getByLabelText("金額"));
    await userEvent.type(dialog.getByLabelText("金額"), "430");
    await expect(dialog.queryByText("登録済みのパン")).not.toBeInTheDocument();
    await expect(args.onQueued).not.toHaveBeenCalled();
  },
};

export const WithoutPaymentMethod: Story = {
  name: "支払い方法が未登録",
  globals: { viewport: { value: "narrow", isRotated: false } },
  args: {
    household: {
      ...storyHousehold,
      id: "story-purchase-first",
      accounts: [],
      pools: [],
      defaultAllocation: [],
    },
  },
};

const categorizedHousehold = {
  ...storyHousehold,
  id: "story-purchase-category-choices",
  categories: similarNamedCategories,
};

function PurchaseCategoryStory(props: ComponentProps<typeof PurchaseCreatePage>) {
  const [queuedCategory, setQueuedCategory] = useState<string | null>(null);
  return (
    <>
      <PurchaseCreatePage
        {...props}
        onQueued={(key) => {
          void listPurchaseOutbox(storyViewerId, categorizedHousehold.id).then((entries) => {
            const queued = entries.find((entry) => entry.idempotencyKey === key);
            setQueuedCategory(queued?.input.items[0]?.categoryId ?? "");
          });
        }}
      />
      <output aria-label="送信するカテゴリID">{queuedCategory}</output>
    </>
  );
}

export const CategoryChoices: Story = {
  args: { household: categorizedHousehold },
  render: (args) => <PurchaseCategoryStory {...args} />,
  beforeEach: async () => {
    await savePurchaseDraft(storyViewerId, categorizedHousehold.id, {
      merchant: "カテゴリ確認店",
      occurredAt: "2026-01-01T12:00",
      recording: { payer: { kind: "SHARED" } },
      itemName: "",
      itemAmount: "",
      categoryId: "",
      items: [],
    });
    return mockStoryApi({ graphql: purchaseGraphql });
  },
};

function PurchaseTimeStory(props: ComponentProps<typeof PurchaseCreatePage>) {
  const [queuedDate, setQueuedDate] = useState("");
  return (
    <>
      <PurchaseCreatePage
        {...props}
        onQueued={(key) => {
          void listPurchaseOutbox(props.memberId, props.household.id).then((entries) => {
            const queued = entries.find((entry) => entry.idempotencyKey === key);
            if (queued) setQueuedDate(`${queued.input.datePrecision} ${queued.input.occurredAt}`);
          });
        }}
      />
      <output aria-label="送信する購入日時">{queuedDate}</output>
    </>
  );
}

export const TimeEntry: Story = {
  args: { household: { ...storyHousehold, id: "story-purchase-time-entry" } },
  render: (args) => <PurchaseTimeStory {...args} />,
};
