import { createFileRoute, Link } from "@tanstack/react-router";
import { Suspense, useCallback } from "react";

import {
  EvidenceLibrary,
  parseDocumentFilters,
  serializeDocumentFilters,
} from "../../pages/imports";
import {
  EditPendingPurchaseForm,
  ObservationReviewQueue,
  readPurchaseEvidence,
  reviewPurchase,
} from "../../pages/ledger";
import { PurchaseReviewQueue, ReviewPage } from "../../pages/review";
import { useHouseholdRouteContext } from "../household-route-context";

const tabs = ["purchases", "documents", "matches"] as const;
const tabLabels = { purchases: "取引", documents: "添付", matches: "一致候補" };

export const Route = createFileRoute("/households/$householdId/review")({
  validateSearch: (search: Record<string, unknown>) => ({
    ...serializeDocumentFilters(parseDocumentFilters(search)),
    ...(search.capture === "1" ? { capture: "1" } : {}),
    tab:
      search.tab === "documents" || search.tab === "matches" || search.capture === "1"
        ? search.tab === "matches"
          ? "matches"
          : "documents"
        : "purchases",
  }),
  component: HouseholdReview,
});

function HouseholdReview() {
  const search = Route.useSearch();
  const { householdId } = Route.useParams();
  const navigate = Route.useNavigate();
  const { household, viewerId, reportUnsavedChanges } = useHouseholdRouteContext();
  const handleCapture = useCallback(() => {
    void navigate({
      replace: true,
      ignoreBlocker: true,
      search: ({ capture: _capture, ...previous }) => previous,
    });
  }, [navigate]);
  if (!household || !viewerId) return null;
  return (
    <ReviewPage
      tabs={tabs.map((tab) => (
        <Link
          key={tab}
          to="/households/$householdId/review"
          params={{ householdId }}
          search={{ tab }}
          aria-current={search.tab === tab ? "page" : undefined}
          activeOptions={{ includeSearch: false }}
          activeProps={{ "aria-current": undefined }}
        >
          {tabLabels[tab]}
        </Link>
      ))}
    >
      <Suspense fallback={<output>読み込み中…</output>}>
        {search.tab === "documents" ? (
          <EvidenceLibrary
            key={household.id}
            householdId={household.id}
            documentFilters={parseDocumentFilters(search)}
            captureRequested={search.capture === "1"}
            onCaptureHandled={handleCapture}
            onApplyDocumentFilters={(filters) =>
              void navigate({ search: { ...serializeDocumentFilters(filters), tab: "documents" } })
            }
            embedded
          />
        ) : search.tab === "matches" ? (
          <ObservationReviewQueue
            key={household.id}
            household={household}
            onUnsavedChanges={reportUnsavedChanges}
          />
        ) : (
          <PurchaseReviewQueue
            key={household.id}
            household={household}
            onUnsavedChanges={reportUnsavedChanges}
            readAttachments={readPurchaseEvidence}
            renderEditor={(options) => (
              <EditPendingPurchaseForm {...options} household={household} />
            )}
            review={reviewPurchase}
          />
        )}
      </Suspense>
    </ReviewPage>
  );
}
