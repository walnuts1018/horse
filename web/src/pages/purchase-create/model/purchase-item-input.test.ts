import { describe, expect, it } from "vitest";

import { invalidPurchaseItemField, normalizeYenDigits } from "./purchase-item-input";

describe("normalizeYenDigits", () => {
  it("keeps half-width and full-width digits while removing separators", () => {
    expect(normalizeYenDigits("１,２３４")).toBe("1234");
    expect(normalizeYenDigits("５00")).toBe("500");
    expect(normalizeYenDigits("￥２，４００円")).toBe("2400");
    expect(normalizeYenDigits("")).toBe("");
  });

  it("does not turn malformed, negative, or decimal amounts into a different payment", () => {
    expect(normalizeYenDigits("1,20")).toBe("1,20");
    expect(normalizeYenDigits("-100")).toBe("-100");
    expect(normalizeYenDigits("12.50")).toBe("12.50");
  });
});

it("validates edited rows without coercing a missing amount into a zero-yen item", () => {
  expect(invalidPurchaseItemField({ name: "  ", amount: "100" })).toBe("name");
  expect(invalidPurchaseItemField({ name: "a".repeat(241), amount: "100" })).toBe("name");
  expect(invalidPurchaseItemField({ name: "りんご", amount: "" })).toBe("amount");
  expect(invalidPurchaseItemField({ name: "りんご", amount: "1000000000001" })).toBe("amount");
  expect(invalidPurchaseItemField({ name: "おまけ", amount: "0" })).toBeNull();
});
