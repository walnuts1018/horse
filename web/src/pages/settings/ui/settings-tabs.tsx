import { Tabs } from "@base-ui/react/tabs";

import { settingsTabs, type SettingsTab } from "../model/settings-navigation";

import styles from "./settings-page.module.css";

export function SettingsTabs({
  activeTab,
  isOwner = true,
}: {
  activeTab: SettingsTab;
  isOwner?: boolean;
}) {
  return (
    <Tabs.List aria-label="設定項目" className={styles.settingsTabs}>
      {settingsTabs
        .filter(({ id }) => isOwner || (id !== "accounts" && id !== "merchants" && id !== "data"))
        .map((tab) => (
          <Tabs.Tab
            key={tab.id}
            value={tab.id}
            className={`button ${activeTab === tab.id ? "button-primary" : "button-soft"}`}
          >
            {tab.label}
          </Tabs.Tab>
        ))}
    </Tabs.List>
  );
}
