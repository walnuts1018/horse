import { createFileRoute, redirect } from "@tanstack/react-router";

import { LedgerPage, parseLedgerSearch, serializeLedgerSearch } from "../../pages/ledger";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/ledger")({
  validateSearch: (search: Record<string, unknown>) =>
    serializeLedgerSearch(parseLedgerSearch(search)),
  beforeLoad: ({ params, search }) => {
    if (search.recordMode !== "observations") return;
    throw redirect({
      to: "/households/$householdId/review",
      params,
      search: { tab: "matches" },
      replace: true,
    });
  },
  component: HouseholdLedger,
});

function HouseholdLedger() {
  const { household, navigateToPage, reportUnsavedChanges } = useHouseholdRouteContext();
  const filters = parseLedgerSearch(Route.useSearch());
  const navigate = Route.useNavigate();
  if (!household) return null;
  return (
    <LedgerPage
      household={household}
      filters={filters}
      onFiltersChange={(updates) =>
        void navigate({
          replace: !updates.purchaseId,
          search: (previous) =>
            serializeLedgerSearch({ ...parseLedgerSearch(previous), ...updates }),
        })
      }
      onAdd={() => navigateToPage("new")}
      onUnsavedChanges={reportUnsavedChanges}
    />
  );
}
