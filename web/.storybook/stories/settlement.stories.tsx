import type { Meta, StoryObj } from "@storybook/react-vite";

import { expect, fn, userEvent } from "storybook/test";

import { SettlementPage } from "../../src/pages/settlement";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql } from "./household-data";

const meta = {
  title: "画面/精算",
  component: SettlementPage,
  args: { household: storyHousehold, onUnsavedChanges: fn() },
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <StorySurface>
        <Story />
      </StorySurface>
    ),
  ],
  beforeEach: ({ parameters }) =>
    mockStoryApi({
      graphql: Array.isArray(parameters.settlementBalances)
        ? withBalances(parameters.settlementBalances)
        : householdGraphql,
    }),
} satisfies Meta<typeof SettlementPage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Balances: Story = {};

export const Deposit: Story = {
  globals: { viewport: { value: "mobile", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByText("花子", { selector: "summary > b" }));
    const amount = await canvas.findByRole("textbox", { name: "入金額" });
    await expect(amount).toHaveValue("28000");
  },
};

export const ClosedMonth: Story = {
  globals: { viewport: { value: "narrow", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "前の月" }));
    await expect(await canvas.findByText("締め済み")).toBeVisible();
  },
};

const withBalances = (amounts: readonly number[]) => ({
  ...householdGraphql,
  SettlementQuery: (variables: Record<string, unknown>) => {
    const { settlement } = householdGraphql.SettlementQuery(variables);
    const lines = settlement.lines.map((line, index) => ({
      ...line,
      amountDueYen: amounts[index] ?? line.amountDueYen,
    }));
    return {
      settlement: {
        ...settlement,
        lines,
        ...("pendingPreview" in settlement && {
          pendingPreview: { lines, differences: [] },
        }),
      },
    };
  },
});

export const Paid: Story = {
  name: "支払いなし",
  globals: { viewport: { value: "narrow", isRotated: false } },
  args: { household: { ...storyHousehold, id: "story-settlement-paid" } },
  parameters: { settlementBalances: [0, 0] },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("list", { name: "メンバー別の精算額" })).toBeVisible();
    await expect(canvas.queryByText("未確認を含む")).not.toBeInTheDocument();
    await expect(canvas.queryByLabelText("入金先")).not.toBeInTheDocument();
  },
};

export const Mixed: Story = {
  name: "支払いと繰越",
  globals: { viewport: { value: "narrow", isRotated: false } },
  args: { household: { ...storyHousehold, id: "story-settlement-mixed" } },
  parameters: { settlementBalances: [2750, -4200] },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("繰越", { exact: true })).toBeVisible();
    await expect(canvas.queryByText("未確認を含む")).not.toBeInTheDocument();
  },
};

export const PendingPurchases: Story = {
  name: "未確認の差額",
  globals: { viewport: { value: "mobile", isRotated: false } },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByText("未確認を含む"));
    const link = await canvas.findByRole("link", { name: "未確認の取引" });
    await expect(link).toHaveAttribute(
      "href",
      expect.stringContaining("reviewStatusFilter=PENDING"),
    );
  },
};
