import type { PurchaseMemberWeight, PurchaseRecordingInput } from "../../../shared/api";
import type { PurchaseDraft } from "../../../shared/lib";

export const maxMemberWeight = 2_147_483_647;

export function positiveMemberWeights(
  allocations: PurchaseMemberWeight[] | undefined,
): PurchaseMemberWeight[] | undefined {
  const positive = allocations?.filter(({ weight }) => weight > 0);
  return positive?.length ? positive : undefined;
}

export function restorePurchaseRecording(draft: PurchaseDraft): PurchaseRecordingInput | undefined {
  if (draft.recording) return draft.recording;
  const legacyPayments =
    draft.paymentAccountId ||
    draft.paymentAllocations?.some(({ paymentAccountId }) => paymentAccountId) ||
    draft.paymentAmountManuallyEdited ||
    (draft.paymentAllocations && draft.paymentAllocations.length > 1);
  return legacyPayments || draft.items.some(({ allocations }) => allocations.length)
    ? undefined
    : {};
}
