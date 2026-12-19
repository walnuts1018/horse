import { expect, it } from "vitest";

import { chooseHousehold, readLastHousehold, rememberHousehold } from "./last-household";
import { writeOfflineDraftScope } from "./offline-draft-scope";

function storage() {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  };
}

it("本人の家計簿だけを記憶し、閲覧できなくなった家計簿は選ばない", () => {
  const browser = storage();
  writeOfflineDraftScope("previous", "legacy", browser);
  expect(readLastHousehold("previous", browser)).toBe("legacy");
  expect(readLastHousehold("current", browser)).toBeUndefined();

  rememberHousehold("current", "remembered", browser);
  expect(readLastHousehold("previous", browser)).toBe("legacy");
  const current = readLastHousehold("current", browser);
  expect(chooseHousehold([{ id: "first" }, { id: "remembered" }], current)).toBe("remembered");
  expect(chooseHousehold([{ id: "first" }], current)).toBe("first");
  expect(chooseHousehold([], current)).toBeUndefined();
});

function denyStorage(): never {
  throw new Error("storage disabled");
}

it("保存が拒否されたときは利用できる家計簿を開く", () => {
  const unavailable = { getItem: denyStorage, setItem: denyStorage };
  expect(() => rememberHousehold("viewer", "other", unavailable)).not.toThrow();
  expect(chooseHousehold([{ id: "first" }], readLastHousehold("viewer", unavailable))).toBe(
    "first",
  );
});
