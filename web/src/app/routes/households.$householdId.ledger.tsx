import { createFileRoute, redirect, useRouter, useRouterState } from "@tanstack/react-router";
import { useCallback, useMemo } from "react";

import {
  LedgerPage,
  parseLedgerSearch,
  serializeLedgerSearch,
  type LedgerSearch,
} from "../../pages/ledger";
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
  const search = Route.useSearch();
  const filters = useMemo(() => parseLedgerSearch(search), [search]);
  const navigate = Route.useNavigate();
  const router = useRouter();
  const { householdId } = Route.useParams();
  const detailOrigin = useRouterState({
    select: ({ location }): string | undefined => {
      const state = location.state;
      if ("ledgerDetailOrigin" in state && typeof state.ledgerDetailOrigin === "string") {
        return state.ledgerDetailOrigin;
      }
      return undefined;
    },
  });
  const changeFilters = useCallback(
    (updates: Partial<LedgerSearch>) => {
      const onlySelection = Object.keys(updates).length === 1 && "purchaseId" in updates;
      const onlySearch = Object.keys(updates).length === 1 && "search" in updates;
      const opening = onlySelection && Boolean(updates.purchaseId);
      const listKey = JSON.stringify([
        householdId,
        serializeLedgerSearch({ ...filters, purchaseId: "" }),
      ]);
      // 明細を直接開いた場合は一覧の履歴がないため、一覧から開いた明細だけ履歴を戻す。
      if (onlySelection && !opening && filters.purchaseId && detailOrigin === listKey) {
        router.history.back();
        return;
      }
      const push = opening && !filters.purchaseId;
      void navigate({
        replace: !push,
        resetScroll: !onlySelection && !onlySearch,
        search: (previous) => serializeLedgerSearch({ ...parseLedgerSearch(previous), ...updates }),
        state: (previous) => ({
          ...previous,
          ledgerDetailOrigin: opening && (push || detailOrigin === listKey) ? listKey : undefined,
        }),
      });
    },
    [detailOrigin, filters, householdId, navigate, router],
  );
  const addPurchase = useCallback(() => navigateToPage("new"), [navigateToPage]);
  if (!household) return null;

  return (
    <LedgerPage
      household={household}
      filters={filters}
      onFiltersChange={changeFilters}
      onAdd={addPurchase}
      onUnsavedChanges={reportUnsavedChanges}
    />
  );
}
