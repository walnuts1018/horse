import { describe, expect, it } from "vitest";

import { japanMonth } from "./japan-month";

describe("japanMonth", () => {
  it("changes months at Japanese midnight rather than UTC midnight", () => {
    expect(japanMonth(new Date("2026-12-31T14:59:59Z"))).toBe("2026-12");
    expect(japanMonth(new Date("2026-12-31T15:00:00Z"))).toBe("2027-01");
  });
});
