import type { Meta, StoryObj } from "@storybook/react-vite";

import { Tabs } from "@base-ui/react/tabs";

import type { SettingsTab } from "../model/settings-navigation";

import { SettingsTabs } from "./settings-tabs";

function SettingsTabsStory({ activeTab }: { activeTab: SettingsTab }) {
  return (
    <Tabs.Root value={activeTab}>
      <SettingsTabs />
    </Tabs.Root>
  );
}

const meta = {
  title: "Pages/Settings/Tabs",
  component: SettingsTabsStory,
  args: { activeTab: "accounts" },
  parameters: { layout: "padded" },
} satisfies Meta<typeof SettingsTabsStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Accounts: Story = {};

export const Allocation: Story = { args: { activeTab: "allocation" } };

export const Export: Story = { args: { activeTab: "export" } };

export const Delete: Story = { args: { activeTab: "delete" } };
