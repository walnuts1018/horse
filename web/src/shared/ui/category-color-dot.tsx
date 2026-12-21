import type { ComponentProps } from "react";

import { categoryColorForId, type CategoryColors } from "../api";

import "./category-color-dot.css";

export function CategoryColorDot({ color, className }: { color: string; className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={className ? `category-color-dot ${className}` : "category-color-dot"}
      style={{ backgroundColor: color }}
    />
  );
}

export function CategoryColorLabel({
  categoryId,
  colors,
  label,
}: {
  categoryId?: string | null;
  colors?: CategoryColors;
  label: string;
}) {
  if (!categoryId) return label;
  return (
    <span className="category-color-label">
      <CategoryColorDot color={categoryColorForId(categoryId, colors)} />
      <span>{label}</span>
    </span>
  );
}

export function CategoryColorSelect({
  categoryId,
  colors,
  className,
  ...select
}: Omit<ComponentProps<"select">, "value" | "multiple"> & {
  categoryId: string;
  colors?: CategoryColors;
}) {
  return (
    <span className={className ? `category-color-select ${className}` : "category-color-select"}>
      <CategoryColorDot color={categoryColorForId(categoryId, colors)} />
      <select value={categoryId} {...select} />
    </span>
  );
}
