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
  beforeEach: () => mockStoryApi({ graphql: householdGraphql }),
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
