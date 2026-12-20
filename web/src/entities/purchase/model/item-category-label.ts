import { canonicalRelayId } from "../../../shared/api";

export type PurchaseCategoryOption = { id: string; label: string };

export function purchaseCategoryLabel(
  categories: readonly PurchaseCategoryOption[],
  id: string | null,
) {
  if (id === null) return "未分類";
  const canonicalId = canonicalRelayId("Category", id);
  return (
    categories.find((row) => canonicalRelayId("Category", row.id) === canonicalId)?.label ??
    "登録時のカテゴリ"
  );
}
