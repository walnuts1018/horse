import type { PurchaseItemMetadataChange } from "../model/item-metadata-preview";

import { purchaseCategoryLabel, type PurchaseCategoryOption } from "../model/item-category-label";

import styles from "./item-metadata-details.module.css";

export function ItemMetadataDetails({
  changes,
  categories,
}: {
  changes: PurchaseItemMetadataChange[] | null;
  categories: readonly PurchaseCategoryOption[];
}) {
  if (!changes) return <p>品目の変更内容を取得できませんでした。</p>;
  return (
    <ul className={styles.changes}>
      {changes.map(({ id, originalName, name, category }) => (
        <li key={id}>
          <strong>{originalName}</strong>
          <dl>
            {name && (
              <div>
                <dt>品名</dt>
                <dd>
                  {name.before} → {name.after}
                </dd>
              </div>
            )}
            {category && (
              <div>
                <dt>カテゴリ</dt>
                <dd>
                  {purchaseCategoryLabel(categories, category.before)} →{" "}
                  {purchaseCategoryLabel(categories, category.after)}
                </dd>
              </div>
            )}
          </dl>
        </li>
      ))}
    </ul>
  );
}
