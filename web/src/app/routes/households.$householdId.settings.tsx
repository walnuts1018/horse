import { createFileRoute } from "@tanstack/react-router";

import {
  defaultSettingsTab,
  isSettingsTab,
  SettingsPage,
  type SettingsTab,
} from "../../pages/settings";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/settings")({
  validateSearch: (
    search: Record<string, unknown>,
  ): Record<string, unknown> & { tab?: SettingsTab; mcpLink?: "failed" } => ({
    tab: isSettingsTab(search.tab) ? search.tab : defaultSettingsTab,
    mcpLink: search.mcpLink === "failed" ? "failed" : undefined,
  }),
  component: HouseholdSettings,
});

function HouseholdSettings() {
  const navigate = Route.useNavigate();
  const { tab = defaultSettingsTab, mcpLink } = Route.useSearch();
  const {
    household,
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
      viewerId={viewerId}
      onLeave={() => onHouseholdLeft(household.id)}
      activeTab={tab}
      mcpLinkFailed={mcpLink === "failed"}
      onSelectTab={(nextTab) =>
        void navigate({ search: (previous) => ({ ...previous, tab: nextTab, mcpLink: undefined }) })
      }
      onUnsavedChanges={reportUnsavedChanges}
      onRefresh={() => refreshHousehold(household.id)}
      onRenameCommitted={(name) => updateHouseholdName(household.id, name)}
      onNotice={showNotice}
    />
  );
}
