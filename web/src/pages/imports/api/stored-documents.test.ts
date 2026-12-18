import { describe, expect, it } from "vitest";

import { parseStoredDocument } from "./stored-documents";

describe("stored evidence", () => {
  const original = {
    id: "document",
    householdId: "household",
    name: "statement.pdf",
    mimeType: "application/pdf",
    createdAt: "2026-12-18T01:00:00Z",
    sourceKind: "bank",
    confirmations: [],
    hasEvidence: false,
    attachments: [],
    attachmentParent: null,
  };

  it("accepts an original document without an extraction job", () => {
    expect(parseStoredDocument(original)).toMatchObject({
      id: original.id,
      isConfirmed: false,
      hasEvidence: false,
    });
    expect(parseStoredDocument({ ...original, confirmations: [{}] }).isConfirmed).toBe(true);
  });

  it("does not create an empty selectable document from invalid API data", () => {
    expect(() => parseStoredDocument({ ...original, id: "" })).toThrow();
  });
});
