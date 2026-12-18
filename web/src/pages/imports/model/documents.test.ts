import { describe, expect, it } from "vitest";

import {
  defaultUploadSourceKind,
  parseDocumentFilters,
  serializeDocumentFilters,
} from "./documents";

describe("evidence filters", () => {
  it("keeps filename and confirmation filters and rejects unknown source kinds", () => {
    const original = { store: "statement", sourceKind: "unknown", confirmed: "false" };
    expect(serializeDocumentFilters(parseDocumentFilters(original))).toEqual({
      store: "statement",
      confirmed: "false",
    });
  });

  it("classifies raw email and CSV even if the browser omitted their MIME type", () => {
    expect(defaultUploadSourceKind(new File([], "receipt.eml"))).toBe("email");
    expect(defaultUploadSourceKind(new File([], "statement.CSV"))).toBe("card");
  });
});
