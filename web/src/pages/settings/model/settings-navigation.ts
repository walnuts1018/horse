import { useEffect, useRef, useSyncExternalStore } from "react";

export const settingsTabs = [
  { id: "members", label: "メンバー", ownerOnly: false },
  { id: "allocation", label: "負担", ownerOnly: false },
  { id: "accounts", label: "決済手段", ownerOnly: true },
  { id: "catalog", label: "カテゴリ", ownerOnly: false },
  { id: "merchants", label: "店舗", ownerOnly: true },
  { id: "export", label: "書き出し", ownerOnly: true },
  { id: "delete", label: "削除", ownerOnly: true },
] as const;

export type SettingsTab = (typeof settingsTabs)[number]["id"];
export const defaultSettingsTab: SettingsTab = "members";

export function parseSettingsTab(value: unknown): SettingsTab {
  if (value === "payment") return "accounts";
  if (value === "planning" || value === "data") return "export";
  return settingsTabs.find(({ id }) => id === value)?.id ?? defaultSettingsTab;
}

const settingsTabByHash: Record<string, SettingsTab> = {
  "pool-settings": "accounts",
  "payment-source-settings": "accounts",
  "default-allocation-settings": "allocation",
};

function getTabFromHash(hash: string): SettingsTab | undefined {
  return settingsTabByHash[hash];
}

const getSetupHashSnapshot = () => window.location.hash.slice(1);
const getSetupHashServerSnapshot = () => "";
const subscribeSetupHash = (onStoreChange: () => void) => {
  window.addEventListener("hashchange", onStoreChange);
  return () => window.removeEventListener("hashchange", onStoreChange);
};

export function useSettingsNavigation(
  activeSettingsTab: SettingsTab,
  selectTab: (tab: SettingsTab) => void,
) {
  const setupHashTarget = useSyncExternalStore(
    subscribeSetupHash,
    getSetupHashSnapshot,
    getSetupHashServerSnapshot,
  );
  const appliedHash = useRef<string | null>(null);

  useEffect(() => {
    if (appliedHash.current === setupHashTarget) return;
    appliedHash.current = setupHashTarget;
    const tab = getTabFromHash(setupHashTarget);
    if (tab !== undefined && tab !== activeSettingsTab) selectTab(tab);
  }, [setupHashTarget, activeSettingsTab, selectTab]);

  return { activeSettingsTab, selectTab };
}
