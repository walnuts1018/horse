import { createFileRoute, Link } from "@tanstack/react-router";

import { AnalysisPage, parseAnalysisSearch } from "../../pages/analysis";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/analysis")({
  validateSearch: parseAnalysisSearch,
  component: HouseholdAnalysis,
});

function HouseholdAnalysis() {
  const { household } = useHouseholdRouteContext();
  const search = Route.useSearch();
  const navigate = Route.useNavigate();
  if (!household) return null;
  return (
    <AnalysisPage
      household={household}
      search={search}
      onSearchChange={(update) =>
        void navigate({ search: (previous) => ({ ...previous, ...update }) })
      }
      renderItemLink={(name, fromMonth, toMonth) => (
        <Link
          to="/households/$householdId/ledger"
          params={{ householdId: household.id }}
          search={{ viewMode: "items", search: name, fromMonth, toMonth }}
          aria-label={`${name}の購入明細を台帳で見る`}
        >
          {name}
        </Link>
      )}
    />
  );
}
