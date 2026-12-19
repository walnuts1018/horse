import type { Household } from "../../../shared/api";

import { useUnmatchedObservations } from "../api/observation/use-unmatched-observations";
import { ObservationLedger } from "./observation-ledger";

import "./ledger-page.css";

export function ObservationReviewQueue({
  household,
  onUnsavedChanges,
}: {
  household: Household;
  onUnsavedChanges: (unsaved: boolean) => void;
}) {
  const unmatched = useUnmatchedObservations(household.id, { state: "UNMATCHED" });
  return (
    <ObservationLedger
      household={household}
      unmatched={unmatched}
      onUnsavedChanges={onUnsavedChanges}
    />
  );
}
