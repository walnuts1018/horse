import { createFileRoute, redirect } from "@tanstack/react-router";

import { parseDocumentFilters, serializeDocumentFilters } from "../../pages/imports";

export const Route = createFileRoute("/households/$householdId/imports")({
  validateSearch: (search: Record<string, unknown>) => ({
    ...serializeDocumentFilters(parseDocumentFilters(search)),
    ...(search.capture === "1" ? { capture: "1" as const } : {}),
  }),
  beforeLoad: ({ params, search }) => {
    throw redirect({
      to: "/households/$householdId/review",
      params,
      search: { ...search, tab: "documents" },
      replace: true,
    });
  },
});
