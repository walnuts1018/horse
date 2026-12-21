import type { Household } from "../../../shared/api";

type Category = Household["categories"][number];

export type CategoryOption = Category & { label: string };

export function categoryOptions(categories: readonly Category[]): CategoryOption[] {
  return categories.map((category) => ({ ...category, label: category.name }));
}
