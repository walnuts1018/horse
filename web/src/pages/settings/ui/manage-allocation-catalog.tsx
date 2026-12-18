import { Check, Pencil, Plus } from "lucide-react";

import type { Household } from "../../../shared/api";
import type { useAllocationCatalog } from "../model/allocation-catalog";

import { isOneOf } from "../../../shared/lib/guard";

import styles from "./settings-page.module.css";

export function ManageAllocationCatalog({
  household,
  allocationHidden,
  catalogHidden,
  model,
}: {
  household: Household;
  allocationHidden: boolean;
  catalogHidden: boolean;
  model: ReturnType<typeof useAllocationCatalog>;
}) {
  const editingRule = model.allocationRules.find((rule) => rule.id === model.editingRuleId);

  return (
    <>
      <section className={`panel ${styles.settingsSection}`} hidden={allocationHidden}>
        <div className={`panel-heading ${styles.panelHeading}`}>
          <div>
            <span className="eyebrow">自動負担</span>
            <h2>優先ルール</h2>
          </div>
          <span className="count-badge">{model.allocationRulesCount}</span>
        </div>
        <div className={styles.settingsRows}>
          {model.allocationRules.map((rule) => (
            <div className={styles.settingRow} key={rule.id}>
              <div className={`pool-avatar ${styles.poolAvatar}`}>
                {rule.target.__typename === "Category"
                  ? "分"
                  : rule.target.__typename === "MerchantAllocationRuleTarget"
                    ? "店"
                    : rule.target.__typename === "ProductConcept"
                      ? "品"
                      : "規"}
              </div>
              <div>
                <b>{rule.target.name}</b>
                <small>
                  {rule.allocations
                    .map(
                      (allocation) =>
                        `${household.pools.find((pool) => pool.id === allocation.poolId)?.name ?? "プール"} ${allocation.weight}`,
                    )
                    .join(" / ")}
                </small>
              </div>
              <button
                className="text-button"
                type="button"
                aria-label={`${rule.target.name}を編集`}
                onClick={() => model.editRule(rule)}
              >
                <Pencil size={14} />
                編集
              </button>
            </div>
          ))}
        </div>
        {model.allocationRulesHasNextPage && (
          <button
            className="text-button"
            type="button"
            disabled={model.allocationRulesPageLoading}
            onClick={() => void model.loadMoreRules()}
          >
            {model.allocationRulesPageLoading ? "読み込み中" : "さらに表示"}
          </button>
        )}
        <form
          className="allocation-rule-form"
          data-unsaved-id="allocation-rule"
          onSubmit={model.saveRule}
        >
          <select
            aria-label="ルールの対象種別"
            value={model.ruleScope}
            onChange={(event) => {
              const scope = event.target.value;
              if (isOneOf(scope, ["CATEGORY", "MERCHANT", "PRODUCT", "PRODUCT_VARIANT"]))
                model.setRuleScope(scope);
            }}
          >
            <option value="CATEGORY">カテゴリ</option>
            <option value="MERCHANT">店名</option>
            <option value="PRODUCT">商品</option>
            <option value="PRODUCT_VARIANT">バリエーション</option>
          </select>
          {model.ruleScope === "CATEGORY" ? (
            <select
              aria-label="対象カテゴリ"
              value={model.ruleCategoryId}
              onChange={(event) => model.setRuleCategoryId(event.target.value)}
              required
            >
              <option value="">カテゴリを選択</option>
              {editingRule?.target.__typename === "Category" &&
                !household.categories.some(
                  (category) => category.id === model.ruleCategoryId && !category.archived,
                ) && (
                  <option value={model.ruleCategoryId}>
                    {editingRule.target.name}（アーカイブ済み）
                  </option>
                )}
              {household.categories
                .filter((category) => !category.archived)
                .map((category) => (
                  <option key={category.id} value={category.id}>
                    {category.name}
                  </option>
                ))}
            </select>
          ) : model.ruleScope === "MERCHANT" ? (
            <input
              aria-label="対象の店名"
              value={model.ruleMerchant}
              onChange={(event) => model.setRuleMerchant(event.target.value)}
              placeholder="店名"
              required
            />
          ) : model.ruleScope === "PRODUCT" ? (
            <select
              aria-label="対象商品"
              value={model.ruleProductId}
              onChange={(event) => model.setRuleProductId(event.target.value)}
              required
            >
              <option value="">商品を選択</option>
              {editingRule?.target.__typename === "ProductConcept" &&
                !model.catalog.some(
                  (product) => product.id === model.ruleProductId && !product.archived,
                ) && (
                  <option value={model.ruleProductId}>
                    {editingRule.target.name}（アーカイブ済み）
                  </option>
                )}
              {model.catalog
                .filter((product) => !product.archived)
                .map((product) => (
                  <option key={product.id} value={product.id}>
                    {product.name}
                  </option>
                ))}
            </select>
          ) : (
            <select
              aria-label="対象バリエーション"
              value={model.ruleVariantId}
              onChange={(event) => model.setRuleVariantId(event.target.value)}
              required
            >
              <option value="">バリエーションを選択</option>
              {editingRule?.target.__typename === "ProductVariant" &&
                !model.catalog.some((product) =>
                  product.variants.some(
                    (variant) => variant.id === model.ruleVariantId && !variant.archived,
                  ),
                ) && (
                  <option value={model.ruleVariantId}>
                    {editingRule.target.name}（アーカイブ済み）
                  </option>
                )}
              {model.catalog.flatMap((product) =>
                product.variants
                  .filter((variant) => !variant.archived)
                  .map((variant) => (
                    <option key={variant.id} value={variant.id}>
                      {product.name} · {variant.name}
                    </option>
                  )),
              )}
            </select>
          )}
          <div className={styles.allocationSettings}>
            {household.pools.map((pool) => (
              <label key={pool.id}>
                <span>{pool.name}</span>
                <div className="number-field">
                  <input
                    inputMode="numeric"
                    value={model.ruleWeights[pool.id] ?? ""}
                    onChange={(event) =>
                      model.setRuleWeights((current) => ({
                        ...current,
                        [pool.id]: event.target.value.replace(/\D/g, ""),
                      }))
                    }
                  />
                  <small>比</small>
                </div>
              </label>
            ))}
          </div>
          <button type="submit" className="button button-primary" disabled={model.pending}>
            <Check size={16} />
            {model.editingRuleId ? "変更を保存" : "ルールを保存"}
          </button>
          {model.editingRuleId && (
            <button
              className="text-button"
              type="button"
              onClick={model.cancelRuleEdit}
              disabled={model.pending}
            >
              編集をやめる
            </button>
          )}
        </form>
      </section>
      <section className={`panel ${styles.settingsSection}`} hidden={catalogHidden}>
        <div className={`panel-heading ${styles.panelHeading}`}>
          <div>
            <span className="eyebrow">商品カタログ</span>
            <h2>商品とバリエーション</h2>
          </div>
          <span className="count-badge">{model.catalog.length}</span>
        </div>
        <div className={styles.settingsRows}>
          {model.catalog.map((product) => (
            <div className={styles.settingRow} key={product.id}>
              <div className={`pool-avatar ${styles.poolAvatar}`}>品</div>
              <div>
                <b>{product.name}</b>
                <small>
                  {product.variants
                    .map((variant) =>
                      [variant.name, variant.brand, variant.packageSize]
                        .filter(Boolean)
                        .join(" · "),
                    )
                    .join(" / ") || "バリエーションなし"}
                </small>
                {product.variants.some((variant) => variant.aliases.length > 0) && (
                  <small>
                    {product.variants
                      .flatMap((variant) =>
                        variant.aliases.map((alias) => `${alias.merchantKey}: ${alias.alias}`),
                      )
                      .join(" / ")}
                  </small>
                )}
              </div>
            </div>
          ))}
        </div>
        <form
          className="inline-create"
          data-unsaved-id="create-concept"
          onSubmit={model.createConcept}
        >
          <input
            aria-label="商品名"
            value={model.conceptName}
            onChange={(event) => model.setConceptName(event.target.value)}
            placeholder="商品名"
            required
          />
          <select
            aria-label="商品のカテゴリ"
            value={model.conceptCategoryId}
            onChange={(event) => model.setConceptCategoryId(event.target.value)}
          >
            <option value="">カテゴリなし</option>
            {household.categories
              .filter((category) => !category.archived)
              .map((category) => (
                <option key={category.id} value={category.id}>
                  {category.name}
                </option>
              ))}
          </select>
          <button type="submit" className="button button-soft" disabled={model.pending}>
            <Plus size={15} />
            追加
          </button>
        </form>
        <form
          className="allocation-rule-form"
          data-unsaved-id="create-variant"
          onSubmit={model.createVariant}
        >
          <select
            aria-label="バリエーションを追加する商品"
            value={model.variantConceptId}
            onChange={(event) => model.setVariantConceptId(event.target.value)}
            required
          >
            <option value="">商品を選択</option>
            {model.catalog
              .filter((product) => !product.archived)
              .map((product) => (
                <option key={product.id} value={product.id}>
                  {product.name}
                </option>
              ))}
          </select>
          <input
            aria-label="バリエーション名"
            value={model.variantName}
            onChange={(event) => model.setVariantName(event.target.value)}
            placeholder="バリエーション名"
            required
          />
          <input
            aria-label="ブランド"
            value={model.variantBrand}
            onChange={(event) => model.setVariantBrand(event.target.value)}
            placeholder="ブランド"
          />
          <input
            aria-label="内容量・規格"
            value={model.variantPackageSize}
            onChange={(event) => model.setVariantPackageSize(event.target.value)}
            placeholder="内容量・規格"
          />
          <button type="submit" className="button button-soft" disabled={model.pending}>
            <Plus size={15} />
            バリエーションを追加
          </button>
        </form>
        <form
          className="allocation-rule-form"
          data-unsaved-id="create-alias"
          onSubmit={model.createAlias}
        >
          <select
            aria-label="別表記を追加するバリエーション"
            value={model.aliasVariantId}
            onChange={(event) => model.setAliasVariantId(event.target.value)}
            required
          >
            <option value="">バリエーションを選択</option>
            {model.catalog.flatMap((product) =>
              product.variants
                .filter((variant) => !variant.archived)
                .map((variant) => (
                  <option key={variant.id} value={variant.id}>
                    {product.name} · {variant.name}
                  </option>
                )),
            )}
          </select>
          <input
            aria-label="別表記の店名"
            value={model.aliasMerchant}
            onChange={(event) => model.setAliasMerchant(event.target.value)}
            placeholder="店名"
            required
          />
          <input
            aria-label="店頭の表記"
            value={model.aliasName}
            onChange={(event) => model.setAliasName(event.target.value)}
            placeholder="店頭の表記"
            required
          />
          <button type="submit" className="button button-soft" disabled={model.pending}>
            <Plus size={15} />
            別表記を追加
          </button>
        </form>
      </section>
    </>
  );
}
