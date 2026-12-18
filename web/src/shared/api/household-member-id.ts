export function householdMemberId(memberId: string) {
  if (!/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(memberId)) return memberId;
  const bytes = memberId.replaceAll("-", "").match(/../g) ?? [];
  return btoa(`Member:${String.fromCharCode(...bytes.map((byte) => Number.parseInt(byte, 16)))}`)
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
}
