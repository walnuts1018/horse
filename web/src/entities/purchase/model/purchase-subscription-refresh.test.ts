import { describe, expect, it } from "vitest";

import {
  purchaseChangeAffectsMembership,
  type PurchaseChange,
} from "./purchase-subscription-refresh";

const updated = (changedFields: PurchaseChange["changedFields"]) =>
  purchaseChange("UPDATED", changedFields);
const itemUpdated = (changedFields: PurchaseChange["changedFields"]) =>
  purchaseChange("ITEM_UPDATED", changedFields);

describe("purchaseChangeAffectsMembership", () => {
  it("refetches only when changed fields can affect the active purchase list", () => {
    expect(purchaseChangeAffectsMembership(updated(["STATUS"]), {})).toBe(false);
    expect(purchaseChangeAffectsMembership(updated(["REVIEW_STATUS"]), {})).toBe(true);
    expect(purchaseChangeAffectsMembership(updated(["OCCURRED_AT"]), {})).toBe(true);
    expect(purchaseChangeAffectsMembership(updated(["MERCHANT"]), {})).toBe(false);
    expect(purchaseChangeAffectsMembership(updated(["MERCHANT"]), { search: "coffee" })).toBe(true);
    expect(purchaseChangeAffectsMembership(itemUpdated(["NAME"]), { search: "coffee" })).toBe(true);
    expect(purchaseChangeAffectsMembership(itemUpdated(["QUANTITY"]), { search: "coffee" })).toBe(
      false,
    );
    expect(
      purchaseChangeAffectsMembership(itemUpdated(["CATEGORY_ID"]), { categoryId: "cat" }),
    ).toBe(true);
    expect(
      purchaseChangeAffectsMembership(itemUpdated(["AMOUNT_YEN"]), { minimumAmount: 100 }),
    ).toBe(true);
  });

  it("refreshes the ledger for confirmations and fields it cannot classify", () => {
    expect(
      purchaseChangeAffectsMembership(updated(["REVIEW_STATUS", "STATUS", "OTHER"]), {
        reviewStatus: "PENDING",
      }),
    ).toBe(true);
    expect(purchaseChangeAffectsMembership(updated(["OTHER"]), {})).toBe(true);
    expect(purchaseChangeAffectsMembership(updated(["CORRECTION"]), {})).toBe(true);
  });

  it("refetches for posted purchases and purchase-level filters", () => {
    expect(purchaseChangeAffectsMembership(purchaseChange("POSTED", ["STATUS"]), {})).toBe(true);
    expect(purchaseChangeAffectsMembership(updated(["MERCHANT"]), { origin: "AI" })).toBe(true);
    expect(
      purchaseChangeAffectsMembership(updated(["MERCHANT"]), { reviewStatus: "PENDING" }),
    ).toBe(true);
    expect(purchaseChangeAffectsMembership(updated(["MERCHANT"]), { hasEvidence: true })).toBe(
      true,
    );
  });

  it("refetches for new purchases and item deletion under item filters", () => {
    expect(purchaseChangeAffectsMembership(purchaseChange("CREATED", []), {})).toBe(true);
    const deleted = purchaseChange("ITEM_DELETED", ["DELETED"]);
    expect(purchaseChangeAffectsMembership(deleted, {})).toBe(false);
    expect(purchaseChangeAffectsMembership(deleted, { itemMode: true })).toBe(true);
    expect(
      purchaseChangeAffectsMembership(purchaseChange("ITEM_DELETED", ["DELETED"]), {
        tagId: "tag",
      }),
    ).toBe(true);
  });

  it("refetches corrections even when an amount filter is active", () => {
    const corrected = purchaseChange("CORRECTED", ["CORRECTION"]);

    expect(purchaseChangeAffectsMembership(corrected, { minimumAmount: 100 })).toBe(true);
    expect(purchaseChangeAffectsMembership(corrected, { maximumAmount: 500 })).toBe(true);
  });

  it("treats null amount bounds as no amount filter", () => {
    const noAmountFilter = { minimumAmount: null, maximumAmount: null };

    expect(purchaseChangeAffectsMembership(itemUpdated(["AMOUNT_YEN"]), noAmountFilter)).toBe(
      false,
    );
    expect(
      purchaseChangeAffectsMembership(itemUpdated(["AMOUNT_YEN"]), {
        ...noAmountFilter,
        minimumAmount: 100,
      }),
    ).toBe(true);
  });
});

function purchaseChange(
  kind: PurchaseChange["kind"],
  changedFields: PurchaseChange["changedFields"],
): PurchaseChange {
  return {
    cursor: "1",
    entityId: "id",
    entityKind: kind === "ITEM_UPDATED" || kind === "ITEM_DELETED" ? "PURCHASE_ITEM" : "PURCHASE",
    kind,
    changedFields,
    purchase: {
      correctionAmountYen: 0,
      correctionCount: 0,
      createdAt: "2025-01-01T00:00:00Z",
      datePrecision: "DATE_TIME",
      hasEvidence: false,
      householdId: "household-id",
      id: "purchase-id",
      items: [],
      merchant: "",
      occurredAt: "2025-01-01T00:00:00Z",
      origin: "MANUAL",
      paymentAllocations: [],
      remainingRefundableAmountYen: 0,
      reviewStatus: "CONFIRMED",
      revision: 1,
      sourceKinds: [],
      status: "POSTED",
      totalYen: 0,
      updatedAt: "2025-01-01T00:00:00Z",
    },
  };
}
