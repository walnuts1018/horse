import { describe, expect, it } from "vitest";

import {
  formatTokyoDate,
  formatTokyoDateTimeLocal,
  parseDateTimeInput,
  parseNonNegativeYen,
  parsePositiveYen,
  parseTokyoDateTimeLocal,
} from "./parse";

describe("yen parsing", () => {
  it("accepts digits with separators and rejects empty, fractional or negative input", () => {
    expect(parseNonNegativeYen("1,200")).toBe(1200);
    expect(parseNonNegativeYen("0")).toBe(0);
    expect(parseNonNegativeYen("")).toBeNull();
    expect(parseNonNegativeYen("abc")).toBeNull();
    expect(parseNonNegativeYen("-1")).toBeNull();
    expect(parseNonNegativeYen("1.5")).toBeNull();
    expect(parseNonNegativeYen("Infinity")).toBeNull();
    expect(parseNonNegativeYen("1000000000001")).toBeNull();
  });

  it("requires a positive amount", () => {
    expect(parsePositiveYen("1")).toBe(1);
    expect(parsePositiveYen("0")).toBeNull();
    expect(parsePositiveYen("")).toBeNull();
  });
});

describe("date parsing", () => {
  it("returns null instead of throwing for invalid dates", () => {
    expect(parseDateTimeInput("")).toBeNull();
    expect(parseDateTimeInput("not-a-date")).toBeNull();
    expect(parseDateTimeInput("2026-03-01T12:00")).toBe(new Date("2026-03-01T12:00").toISOString());
  });

  it("formats and parses datetime-local values in Asia/Tokyo", () => {
    expect(formatTokyoDateTimeLocal("2026-03-01T03:00:00Z")).toBe("2026-03-01T12:00");
    expect(parseTokyoDateTimeLocal("2026-03-01T12:00")).toBe("2026-03-01T03:00:00.000Z");
    expect(parseTokyoDateTimeLocal("")).toBeNull();
    expect(parseTokyoDateTimeLocal("2026-13-01T12:00")).toBeNull();
  });

  it("round-trips datetime-local values regardless of the process timezone", () => {
    for (const value of [
      "2026-01-01T00:00",
      "2026-03-01T12:00",
      "2026-08-31T23:59",
      "2026-12-31T09:05",
    ]) {
      const iso = parseTokyoDateTimeLocal(value);
      expect(iso).not.toBeNull();
      expect(formatTokyoDateTimeLocal(iso ?? "")).toBe(value);
    }
  });

  it("formats date input values in Asia/Tokyo", () => {
    expect(formatTokyoDate("2026-10-31T15:00:00Z")).toBe("2026-11-01");
    expect(formatTokyoDate("2026-03-01T03:00:00Z")).toBe("2026-03-01");
    expect(formatTokyoDate("invalid")).toBe("");
  });
});
