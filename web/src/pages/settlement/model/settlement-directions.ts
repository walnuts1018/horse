type MemberBalance = { memberId: string; memberName: string; netYen: number };

type Participant =
  | { kind: "member"; id: string; name: string }
  | { kind: "shared"; name: "共用口座" };

type Balance = { participant: Participant; amountYen: number };
type Direction = { from: Participant; to: Participant; amountYen: number };

export function settlementDirections(
  members: readonly MemberBalance[],
  sharedCarryYen: number,
): { personal: Direction[]; shared: Direction[]; isProposal: boolean } | null {
  if (
    !Number.isSafeInteger(sharedCarryYen) ||
    members.some(({ netYen }) => !Number.isSafeInteger(netYen)) ||
    members.reduce((sum, { netYen }) => sum + BigInt(netYen), 0n) !== BigInt(sharedCarryYen)
  )
    return null;

  const outgoing: Balance[] = [];
  const incoming: Balance[] = [];
  const add = (participant: Participant, amountYen: number) => {
    if (amountYen < 0) outgoing.push({ participant, amountYen: -amountYen });
    if (amountYen > 0) incoming.push({ participant, amountYen });
  };
  for (const { memberId, memberName, netYen } of members) {
    add({ kind: "member", id: memberId, name: memberName || "元メンバー" }, netYen);
  }
  // 共用の残りは受取超過の合計なので、メンバー間で相殺できない差額だけを共用口座に割り当てる。
  add({ kind: "shared", name: "共用口座" }, -sharedCarryYen);

  const personal: Direction[] = [];
  const shared: Direction[] = [];
  let fromIndex = 0;
  let toIndex = 0;
  while (fromIndex < outgoing.length && toIndex < incoming.length) {
    const from = outgoing[fromIndex]!;
    const to = incoming[toIndex]!;
    const amountYen = Math.min(from.amountYen, to.amountYen);
    const destination =
      from.participant.kind === "member" && to.participant.kind === "member" ? personal : shared;
    destination.push({ from: from.participant, to: to.participant, amountYen });
    from.amountYen -= amountYen;
    to.amountYen -= amountYen;
    if (from.amountYen === 0) fromIndex++;
    if (to.amountYen === 0) toIndex++;
  }
  // 支払元と受取先の両方に複数の残額があると、同じ純額を満たす別の組み合わせが成立する。
  return { personal, shared, isProposal: outgoing.length > 1 && incoming.length > 1 };
}
