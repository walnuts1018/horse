import { Tabs } from "@base-ui/react/tabs";

import { settingsTabs } from "../model/settings-navigation";

import styles from "./settings-page.module.css";

export function SettingsTabs({ isOwner = true }: { isOwner?: boolean }) {
  return (
    <Tabs.List aria-label="設定項目" className={styles.settingsTabs}>
      {settingsTabs
        .filter(({ id }) => isOwner || (id !== "accounts" && id !== "merchants" && id !== "data"))
        .map((tab) => (
          <Tabs.Tab key={tab.id} value={tab.id} className={styles.settingTab}>
            {tab.label}
          </Tabs.Tab>
        ))}
    </Tabs.List>
  );
}
