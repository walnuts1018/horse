import { createFileRoute } from "@tanstack/react-router";
import { useCallback, useMemo } from "react";

import {
  EvidenceLibrary,
  parseDocumentFilters,
  serializeDocumentFilters,
} from "../../pages/imports";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/imports")({
  validateSearch: (search: Record<string, unknown>) => ({
    ...serializeDocumentFilters(parseDocumentFilters(search)),
    ...(search.capture === "1" ? { capture: "1" } : {}),
  }),
  component: HouseholdImports,
});

function HouseholdImports() {
  const search = Route.useSearch();
  const navigate = Route.useNavigate();
  const documentFilters = useMemo(() => parseDocumentFilters(search), [search]);
  const handleCaptureHandled = useCallback(
    () =>
      void navigate({
        search: (previous) => {
          const next = { ...previous };
          delete next.capture;
          return next;
        },
      }),
    [navigate],
  );
  const { household, viewerId } = useHouseholdRouteContext();
  if (!household || !viewerId) return null;
  return (
    <EvidenceLibrary
      key={household.id}
      householdId={household.id}
      captureRequested={search.capture === "1"}
      onCaptureHandled={handleCaptureHandled}
      documentFilters={documentFilters}
      onApplyDocumentFilters={(filters) =>
        void navigate({
          search: (previous) => {
            const next = { ...previous };
            for (const key of ["store", "from", "to", "sourceKind", "confirmed"] as const) {
              delete next[key];
            }
            return { ...next, ...serializeDocumentFilters(filters) };
          },
        })
      }
    />
  );
}
