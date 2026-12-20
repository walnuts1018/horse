import type { Household } from "../../../shared/api";

type Category = Household["categories"][number];

function categoryBreadcrumb(
  start: Category,
  byId: ReadonlyMap<string, Category>,
  canVisit: (category: Category) => boolean,
): string | null {
  const visited = new Set<string>();
  const names: string[] = [];
  let current: Category | undefined = start;
  while (current) {
    if (!canVisit(current) || visited.has(current.id)) return null;
    visited.add(current.id);
    names.push(current.name);
    if (!current.parentId) return names.toReversed().join(" › ");
    current = byId.get(current.parentId);
  }
  return null;
}

export function categoryParentOptions(categories: readonly Category[], moving?: string) {
  const byId = new Map(categories.map((category) => [category.id, category]));
  return categories
    .flatMap((category) => {
      const label = categoryBreadcrumb(
        category,
        byId,
        (entry) => !entry.archived && entry.id !== moving,
      );
      return label === null ? [] : [{ id: category.id, label }];
    })
    .toSorted((first, second) => first.label.localeCompare(second.label, "ja"));
}

export type CategoryOption = Category & {
  label: string;
  parentContext: string | null;
};

export function categoryOptions(categories: readonly Category[]): CategoryOption[] {
  const byId = new Map(categories.map((category) => [category.id, category]));
  const parentsByName = new Map<string, Set<string | null>>();
  for (const category of categories) {
    const parents = parentsByName.get(category.name) ?? new Set<string | null>();
    parents.add(category.parentId ?? null);
    parentsByName.set(category.name, parents);
  }
  return categories.map((category) => {
    if ((parentsByName.get(category.name)?.size ?? 0) <= 1) {
      return { ...category, label: category.name, parentContext: null };
    }
    const parent = category.parentId ? byId.get(category.parentId) : undefined;
    const label = parent ? categoryBreadcrumb(parent, byId, () => true) : null;
    const parentContext = label ?? (category.parentId ? "上位カテゴリ不明" : "最上位");
    return { ...category, label: `${parentContext}の${category.name}`, parentContext };
  });
}
