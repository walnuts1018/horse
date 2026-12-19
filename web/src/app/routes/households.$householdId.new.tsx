import { createFileRoute } from "@tanstack/react-router";

import { PurchaseCreatePage } from "../../pages/purchase-create";
import { useHouseholdRouteContext } from "../household-route-context";

export const Route = createFileRoute("/households/$householdId/new")({ component: NewPurchase });

function NewPurchase() {
  const {
    household,
    viewerId,
    onBackFromPurchase,
    onPurchaseQueued,
    reportUnsavedChanges,
    refreshHousehold,
  } = useHouseholdRouteContext();
  if (!household || !viewerId) return null;
  return (
    <PurchaseCreatePage
      household={household}
      memberId={viewerId}
      onBack={onBackFromPurchase}
      onUnsavedChanges={reportUnsavedChanges}
      onQueued={onPurchaseQueued}
      onAccountCreated={refreshHousehold}
    />
  );
}
