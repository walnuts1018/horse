import { isRecord, type PurchaseDraft, type PurchaseDraftItem } from "../../../shared/lib";
import { maxMemberWeight } from "./purchase-recording";

function isMemberAllocations(value: unknown) {
  return (
    value === undefined ||
    (Array.isArray(value) &&
      value.every(
        (entry) =>
          isRecord(entry) &&
          typeof entry.memberId === "string" &&
          typeof entry.weight === "number" &&
          Number.isInteger(entry.weight) &&
          entry.weight >= 0 &&
          entry.weight <= maxMemberWeight,
      ))
  );
}

function isRecording(value: unknown) {
  if (value === undefined) return true;
  if (!isRecord(value) || !isMemberAllocations(value.memberAllocations)) return false;
  if (value.paymentIdentifier !== undefined && typeof value.paymentIdentifier !== "string")
    return false;
  const payer = value.payer;
  return (
    payer === undefined ||
    (isRecord(payer) &&
      (payer.kind === "MEMBER"
        ? typeof payer.memberId === "string" && payer.memberId.length > 0
        : (payer.kind === "SHARED" || payer.kind === "UNKNOWN") && payer.memberId === undefined))
  );
}

function isDraftItem(value: unknown): value is PurchaseDraftItem {
  return (
    isRecord(value) &&
    typeof value.key === "string" &&
    typeof value.name === "string" &&
    typeof value.amount === "string" &&
    (value.quantity === undefined || typeof value.quantity === "string") &&
    (value.quantityUnit === undefined || typeof value.quantityUnit === "string") &&
    typeof value.categoryId === "string" &&
    (value.productVariantId === undefined || typeof value.productVariantId === "string") &&
    isMemberAllocations(value.memberAllocations) &&
    Array.isArray(value.allocations) &&
    value.allocations.every(
      (allocation) =>
        isRecord(allocation) &&
        typeof allocation.poolId === "string" &&
        typeof allocation.weight === "number",
    )
  );
}

export function decodeSharedPurchaseDraft(payload: string): PurchaseDraft {
  let value: unknown;
  try {
    value = JSON.parse(payload);
  } catch (cause) {
    throw new Error("共有下書きを読み込めません", { cause });
  }
  if (!isSharedPurchaseDraft(value)) {
    throw new Error("共有下書きを読み込めません");
  }
  return value;
}

function isSharedPurchaseDraft(value: unknown): value is PurchaseDraft {
  return (
    isRecord(value) &&
    typeof value.merchant === "string" &&
    typeof value.occurredAt === "string" &&
    typeof value.itemName === "string" &&
    typeof value.itemAmount === "string" &&
    typeof value.categoryId === "string" &&
    Array.isArray(value.items) &&
    value.items.every(isDraftItem) &&
    isRecording(value.recording) &&
    (value.paymentAccountId === undefined || typeof value.paymentAccountId === "string") &&
    (value.selectedProductVariantId === undefined ||
      typeof value.selectedProductVariantId === "string") &&
    (value.paymentAutoTotal === undefined || typeof value.paymentAutoTotal === "boolean") &&
    (value.paymentAmountManuallyEdited === undefined ||
      typeof value.paymentAmountManuallyEdited === "boolean") &&
    (value.paymentAllocations === undefined ||
      (Array.isArray(value.paymentAllocations) &&
        value.paymentAllocations.every(
          (allocation) =>
            isRecord(allocation) &&
            typeof allocation.paymentAccountId === "string" &&
            typeof allocation.amountYen === "string",
        )))
  );
}

export function encodeSharedPurchaseDraft(draft: PurchaseDraft) {
  // サーバーでJSONオブジェクトのキー順が変わっても、同じ内容を別の編集として扱わない。
  return JSON.stringify(draft, (_key, value: unknown) =>
    isRecord(value)
      ? Object.fromEntries(
          Object.entries(value).toSorted(([left], [right]) =>
            left === right ? 0 : left < right ? -1 : 1,
          ),
        )
      : value,
  );
}
