import { describe, expect, it } from "vitest";

import { normalizeYenDigits } from "./purchase-item-input";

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
