import { describe, expect, it } from "vitest";

import { candidateListReducer, emptyCandidateList } from "./observation-candidate-list";

const node = (id: string) => ({ id });

describe("candidateListReducer", () => {
  it("replaces the first page and appends later pages without duplicates", () => {
    const first = candidateListReducer(emptyCandidateList<{ id: string }>(), {
      type: "loaded",
      items: [node("a"), node("b")],
      page: { endCursor: "b", hasNextPage: true },
      append: false,
    });
    const second = candidateListReducer(first, {
      type: "loaded",
      items: [node("b"), node("c")],
      page: { endCursor: "c", hasNextPage: false },
      append: true,
    });

    expect(second.items.map(({ id }) => id)).toEqual(["a", "b", "c"]);
    expect(second.page).toEqual({ endCursor: "c", hasNextPage: false });
  });

  it("keeps items and selection when the mode is left, clearing only progress", () => {
    const loaded = candidateListReducer(
      { ...emptyCandidateList<{ id: string }>(), items: [node("a")], selectedId: "a" },
      { type: "start" },
    );
    const left = candidateListReducer(loaded, { type: "deactivate" });

    expect(left.loading).toBe(false);
    expect(left.items).toEqual([node("a")]);
    expect(left.selectedId).toBe("a");
  });

  it("keeps fetched candidates when discarded but clears the selection", () => {
    const selected = candidateListReducer(
      {
        ...emptyCandidateList<{ id: string }>(),
        items: [node("a")],
        selectedId: "a",
        page: { endCursor: "a", hasNextPage: false },
      },
      { type: "discard" },
    );

    expect(selected.items).toEqual([node("a")]);
    expect(selected.page).toEqual({ endCursor: "a", hasNextPage: false });
    expect(selected.selectedId).toBe("");
  });

  it("stores errors and resets the whole list", () => {
    const failed = candidateListReducer(emptyCandidateList<{ id: string }>(), {
      type: "failed",
      message: "network error",
    });
    expect(failed.error).toBe("network error");
    expect(candidateListReducer(failed, { type: "reset" })).toEqual(emptyCandidateList());
  });
});
