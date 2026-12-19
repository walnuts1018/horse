import { createFileRoute, redirect } from "@tanstack/react-router";

import { analysisMonths, parseAnalysisSearch } from "../../pages/analysis";
import { parseLedgerSearch, serializeLedgerSearch } from "../../pages/ledger";
import { japanMonth } from "../../shared/lib";

export const Route = createFileRoute("/households/$householdId/analysis")({
  validateSearch: (search: Record<string, unknown>) => ({
    ...serializeLedgerSearch(parseLedgerSearch(search)),
    ...parseAnalysisSearch(search),
  }),
  beforeLoad: ({ params, search }) => {
    const { dimension, ...filters } = search;
    const months = analysisMonths(search, japanMonth(new Date()));
    throw redirect({
      to: "/households/$householdId/ledger",
      params,
      search: serializeLedgerSearch(
        parseLedgerSearch({
          ...filters,
          viewMode: filters.viewMode ?? (dimension === "item" ? "items" : undefined),
          fromMonth: filters.fromMonth ?? months[0],
          toMonth: filters.toMonth ?? months.at(-1),
        }),
      ),
      replace: true,
    });
  },
});
