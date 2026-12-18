import type { Meta, StoryObj } from "@storybook/react-vite";

import { fn } from "storybook/test";

import { HomePage } from "../../src/pages/home";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql } from "./household-data";

const meta = {
  title: "画面/ホーム",
  component: HomePage,
  args: { household: storyHousehold, onNavigateToPurchase: fn() },
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <StorySurface>
        <Story />
      </StorySurface>
    ),
  ],
  beforeEach: () => mockStoryApi({ graphql: householdGraphql }),
} satisfies Meta<typeof HomePage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Overview: Story = {};

export const Mobile: Story = {
  globals: { viewport: { value: "mobile", isRotated: false } },
};
