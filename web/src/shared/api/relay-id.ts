export function canonicalRelayId(kind: "Member" | "Category" | "PurchaseItem", value: string) {
  if (!/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(value)) return value;
  const bytes = value.replaceAll("-", "").match(/../g) ?? [];
  return btoa(`${kind}:${String.fromCharCode(...bytes.map((byte) => Number.parseInt(byte, 16)))}`)
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
}
