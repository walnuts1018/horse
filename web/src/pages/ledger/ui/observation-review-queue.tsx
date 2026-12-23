import { useState } from "react";

import type { Household } from "../../../shared/api";

import { ObservationImportDialog } from "../../../features/observation-import";
import { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";
import { ObservationLedger } from "./observation-ledger";
import { ReviewedObservations } from "./reviewed-observations";

import "./ledger-page.css";

const views = [
  { id: "unmatched", name: "未照合" },
  { id: "linked", name: "照合済み" },
  { id: "ignored", name: "除外済み" },
] as const;

export function ObservationReviewQueue({
  household,
  onUnsavedChanges,
  fetchFresh = false,
}: {
  household: Household;
  fetchFresh?: boolean;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const [view, setView] = useState<(typeof views)[number]["id"]>("unmatched");
  const [changed, setChanged] = useState(false);
  const [dirty, setDirty] = useState(false);
  return (
    <>
      <fieldset className="ledger-range-toggle observation-view-switch" aria-label="照合状態">
        {views.map(({ id, name }) => (
          <button
            key={id}
            type="button"
            className="button button-soft"
            aria-pressed={view === id}
            disabled={dirty && view !== id}
            onClick={() => setView(id)}
          >
            {name}
          </button>
        ))}
      </fieldset>
      {view === "unmatched" ? (
        <UnmatchedQueue
          household={household}
          reload={changed || fetchFresh}
          onUnsavedChanges={(unsaved) => {
            setDirty(unsaved);
            onUnsavedChanges(unsaved);
          }}
        />
      ) : (
        <ReviewedObservations
          key={view}
          householdId={household.id}
          view={view}
          onReturnedToUnmatched={() => setChanged(true)}
        />
      )}
    </>
  );
}

function UnmatchedQueue({
  household,
  reload,
  onUnsavedChanges,
}: {
  household: Household;
  reload: boolean;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const [notice, setNotice] = useState("");
  const unmatched = useUnmatchedObservations(household.id, {
    state: "UNMATCHED",
    fetchPolicy: reload ? "network-only" : "store-or-network",
  });
  return (
    <>
      <div className="ledger-purchase-actions">
        <ObservationImportDialog
          householdId={household.id}
          onRegistered={(registrationMessage) => {
            setNotice(registrationMessage);
            unmatched.refresh();
          }}
        />
        {notice && <output aria-live="polite">{notice}</output>}
      </div>
      <ObservationLedger
        household={household}
        unmatched={unmatched}
        onUnsavedChanges={onUnsavedChanges}
      />
    </>
  );
}
