import { useState } from "react";

import type { Household } from "../../../shared/api";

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
}: {
  household: Household;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const [view, setView] = useState<(typeof views)[number]["id"]>("unmatched");
  const [changed, setChanged] = useState(false);
  const [dirty, setDirty] = useState(false);
  return (
    <>
      <div className="ledger-range-toggle" role="group" aria-label="照合状態">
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
      </div>
      {view === "unmatched" ? (
        <UnmatchedQueue
          household={household}
          reload={changed}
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
          onUnlinked={() => setChanged(true)}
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
  const unmatched = useUnmatchedObservations(household.id, {
    state: "UNMATCHED",
    fetchPolicy: reload ? "network-only" : "store-or-network",
  });
  return (
    <ObservationLedger
      household={household}
      unmatched={unmatched}
      onUnsavedChanges={onUnsavedChanges}
    />
  );
}
