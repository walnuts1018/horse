import { createFileRoute, Link } from "@tanstack/react-router";
import { Suspense, useCallback, useState } from "react";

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
import { CorrectionProposalQueue, PurchaseReviewQueue, ReviewPage } from "../../pages/review";
import { SwipeTabPanel } from "../../shared/ui/swipe-tab-panel";
import { useHouseholdRouteContext } from "../household-route-context";

const tabs = ["purchases", "documents", "matches", "corrections"] as const;
const tabLabels = {
  purchases: "取引",
  documents: "添付",
  matches: "一致候補",
  corrections: "訂正",
};

export const Route = createFileRoute("/households/$householdId/review")({
  validateSearch: (search: Record<string, unknown>) => ({
    ...serializeDocumentFilters(parseDocumentFilters(search)),
    ...(search.capture === "1" ? { capture: "1" } : {}),
    tab:
      search.tab === "matches"
        ? "matches"
        : search.tab === "documents" || search.capture === "1"
          ? "documents"
          : search.tab === "corrections"
            ? "corrections"
            : "purchases",
  }),
  component: HouseholdReview,
});

function HouseholdReview() {
  const search = Route.useSearch();
  const { householdId } = Route.useParams();
  const navigate = Route.useNavigate();
  const [observationsChanged, setObservationsChanged] = useState(false);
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
        >
          {tabLabels[tab]}
        </Link>
      ))}
    >
      <SwipeTabPanel
        tabs={tabs}
        activeTab={search.tab}
        onTabChange={(tab) => void navigate({ search: { tab } })}
      >
        <Suspense fallback={<output>読み込み中…</output>}>
          {search.tab === "documents" ? (
            <EvidenceLibrary
              key={household.id}
              householdId={household.id}
              documentFilters={parseDocumentFilters(search)}
              captureRequested={search.capture === "1"}
              onCaptureHandled={handleCapture}
              onObservationRegistered={() => setObservationsChanged(true)}
              onApplyDocumentFilters={(filters) =>
                void navigate({
                  search: { ...serializeDocumentFilters(filters), tab: "documents" },
                })
              }
              embedded
            />
          ) : search.tab === "matches" ? (
            <ObservationReviewQueue
              key={household.id}
              household={household}
              fetchFresh={observationsChanged}
              onUnsavedChanges={reportUnsavedChanges}
            />
          ) : search.tab === "corrections" ? (
            <CorrectionProposalQueue key={household.id} household={household} />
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
      </SwipeTabPanel>
    </ReviewPage>
  );
}
