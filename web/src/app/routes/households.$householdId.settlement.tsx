import { createFileRoute, redirect } from "@tanstack/react-router";

import { SettlementPage } from "../../pages/settlement";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/settlement")({
  beforeLoad: ({ location, params }) => {
    if (["month", "period", "date"].some((key) => key in location.search)) {
      throw redirect({
        to: "/households/$householdId/settlement",
        params,
        search: {},
        replace: true,
      });
    }
  },
  component: HouseholdSettlement,
});

function HouseholdSettlement() {
  const { household, viewerId, reportUnsavedChanges } = useHouseholdRouteContext();
  if (!household || !viewerId) return null;
  return (
    <SettlementPage
      key={JSON.stringify([viewerId, household.id])}
      viewerId={viewerId}
      household={household}
      onUnsavedChanges={reportUnsavedChanges}
    />
  );
}
