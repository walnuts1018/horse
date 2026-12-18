import { Tabs } from "@base-ui/react/tabs";

import { settingsTabs, type SettingsTab } from "../model/settings-navigation";

import styles from "./settings-page.module.css";

export function SettingsTabs({
  activeTab,
  onSelect,
}: {
  activeTab: SettingsTab;
  onSelect: (tab: SettingsTab) => void;
}) {
  return (
    <Tabs.Root
      value={activeTab}
      onValueChange={(value) => {
        const nextTab = settingsTabs.find((tab) => tab.id === value);
        if (nextTab) {
          onSelect(nextTab.id);
        }
      }}
    >
      <Tabs.List aria-label="設定項目" className={styles.settingsTabs}>
        {settingsTabs.map((tab) => (
          <Tabs.Tab
            key={tab.id}
            value={tab.id}
            className={`button ${activeTab === tab.id ? "button-primary" : "button-soft"}`}
          >
            {tab.label}
          </Tabs.Tab>
        ))}
      </Tabs.List>
    </Tabs.Root>
  );
}
