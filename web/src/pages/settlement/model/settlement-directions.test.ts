import { expect, it } from "vitest";

import { settlementDirections } from "./settlement-directions";

function balances(...amounts: number[]) {
  return amounts.map((netYen, index) => ({
    memberId: String(index),
    memberName: `メンバー${index}`,
    netYen,
  }));
}

it("支払う人から受け取る人に割り当て、複数人の金額を保存する", () => {
  const directions = settlementDirections(balances(500, -900, 1_200, -800), 0);
  expect(
    directions?.personal.map(({ from, to, amountYen }) => [from.name, to.name, amountYen]),
  ).toEqual([
    ["メンバー1", "メンバー0", 500],
    ["メンバー1", "メンバー2", 400],
    ["メンバー3", "メンバー2", 800],
  ]);
  expect(directions?.shared).toEqual([]);
  expect(directions?.isProposal).toBe(true);
});

it("メンバー間で相殺できない差額だけを共用口座との精算にする", () => {
  const surplus = settlementDirections(balances(800, -500), 300);
  expect(surplus?.personal).toHaveLength(1);
  expect(surplus?.shared).toMatchObject([
    { from: { kind: "shared" }, to: { id: "0" }, amountYen: 300 },
  ]);
  const shortage = settlementDirections(balances(-300, -200), -500);
  expect(shortage?.personal).toEqual([]);
  expect(shortage?.shared).toMatchObject([
    { from: { id: "0" }, to: { kind: "shared" }, amountYen: 300 },
    { from: { id: "1" }, to: { kind: "shared" }, amountYen: 200 },
  ]);
});

it("共用口座を含めても、支払元か受取先が1つなら組み合わせは一意", () => {
  expect(settlementDirections(balances(500, -500), 0)?.isProposal).toBe(false);
  expect(settlementDirections(balances(700, -500), 200)?.isProposal).toBe(false);
  expect(settlementDirections(balances(450, 250, -500), 200)?.isProposal).toBe(true);
});

it("差額がないときは送金を示さず、不整合な残額からも相手を推定しない", () => {
  expect(settlementDirections(balances(0, 0), 0)).toEqual({
    personal: [],
    shared: [],
    isProposal: false,
  });
  expect(settlementDirections(balances(300, -100), 0)).toBeNull();
});
