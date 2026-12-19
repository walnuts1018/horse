import { createFileRoute } from "@tanstack/react-router";

import {
  defaultSettingsTab,
  parseSettingsTab,
  SettingsHouseholdSwitcher,
  SettingsPage,
  type SettingsTab,
} from "../../pages/settings";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/settings")({
  validateSearch: (
    search: Record<string, unknown>,
  ): Record<string, unknown> & { tab?: SettingsTab } => ({
    tab: parseSettingsTab(search.tab),
  }),
  component: HouseholdSettings,
});

function HouseholdSettings() {
  const navigate = Route.useNavigate();
  const { tab = defaultSettingsTab } = Route.useSearch();
  const {
    household,
    householdSwitch,
    refreshHousehold,
    updateHouseholdName,
    onHouseholdLeft,
    reportUnsavedChanges,
    showNotice,
    viewerId,
  } = useHouseholdRouteContext();
  if (!household) return null;
  return (
    <SettingsPage
      key={household.id}
      household={household}
      householdSwitcher={<SettingsHouseholdSwitcher household={household} {...householdSwitch} />}
      viewerId={viewerId}
      onLeave={() => onHouseholdLeft(household.id)}
      activeTab={tab}
      onSelectTab={(nextTab) =>
        void navigate({ search: (previous) => ({ ...previous, tab: nextTab }) })
      }
      onUnsavedChanges={reportUnsavedChanges}
      onRefresh={() => refreshHousehold(household.id)}
      onRenameCommitted={(name) => updateHouseholdName(household.id, name)}
      onNotice={showNotice}
    />
  );
}
