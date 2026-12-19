// UUIDのバイト順をキーにすると、端数が同じ場合もサーバーと同じメンバーに1円を配分できる。
function memberSortKey(id: string): string {
  try {
    const decoded = atob(id.replaceAll("-", "+").replaceAll("_", "/"));
    if (decoded.startsWith("Member:") && decoded.length === 23) return decoded.slice(7);
  } catch {
    return id;
  }
  return id;
}

export function previewMemberBurdens(amount: string, weights: Record<string, string>) {
  const parts = Object.entries(weights).flatMap(([id, value]) => {
    const weight = Number(value);
    return Number.isSafeInteger(weight) && weight > 0 && weight <= 2_147_483_647
      ? [{ id, weight: BigInt(weight) }]
      : [];
  });
  if (!/^-?\d+$/.test(amount) || parts.length === 0) return new Map<string, number>();
  const signed = BigInt(amount);
  const total = signed < 0 ? -signed : signed;
  if (total > 1_000_000_000_000n) return new Map<string, number>();
  const divisor = parts.reduce((sum, row) => sum + row.weight, 0n);
  const apportioned = parts.map(({ id, weight }) => {
    const numerator = total * weight;
    return { id, key: memberSortKey(id), yen: numerator / divisor, remainder: numerator % divisor };
  });
  apportioned.sort((left, right) =>
    left.remainder !== right.remainder
      ? left.remainder > right.remainder
        ? -1
        : 1
      : left.key < right.key
        ? -1
        : left.key > right.key
          ? 1
          : 0,
  );
  const unallocated = total - apportioned.reduce((sum, row) => sum + row.yen, 0n);
  return new Map(
    apportioned.map(({ id, yen }, index) => [
      id,
      Number(yen + (index < Number(unallocated) ? 1n : 0n)) * (signed < 0 ? -1 : 1),
    ]),
  );
}
