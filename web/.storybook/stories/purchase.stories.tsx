import type { Meta, StoryObj } from "@storybook/react-vite";

import { fn } from "storybook/test";

import { PurchaseCreatePage } from "../../src/pages/purchase-create";
import { japanMonth, savePurchaseDraft } from "../../src/shared/lib";
import {
  mockStoryApi,
  storyFoodCategoryId,
  storyHousehold,
  storyOtherMemberId,
  storyViewerId,
  StorySurface,
} from "./fixtures";
import { householdGraphql } from "./household-data";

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
  beforeEach: () =>
    mockStoryApi({
      graphql: {
        ...householdGraphql,
        MemberAllocationDefaultsQuery: () => ({
          memberAllocationDefaults: [
            { memberId: storyViewerId, weight: 2 },
            { memberId: storyOtherMemberId, weight: 3 },
          ],
        }),
      },
    }),
} satisfies Meta<typeof PurchaseCreatePage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Entry: Story = {};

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
