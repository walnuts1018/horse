import { Pencil, Plus, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";

import type { EditableCorrectionBaseline } from "../api/correct-recorded-purchase";

import { categoryOptions } from "../../../entities/household";
import { PurchaseTimeInput } from "../../../entities/purchase";
import { makeIdempotencyKey, type Household } from "../../../shared/api";
import { formatYen, MAX_YEN } from "../../../shared/lib";
import {
  displayMeasureFields,
  recordedDateFields,
  recordedMeasureFields,
  type DetailDraft,
} from "../model/detail-correction";
import {
  correctionWeightMax,
  payerValue,
  type RecordedPayer,
} from "../model/recorded-purchase-correction";
import { PurchaseMeasureFields } from "./purchase-measure-fields";

import styles from "./correct-recorded-purchase-form.module.css";
import measureStyles from "./purchase-measure-fields.module.css";

type DetailItem = EditableCorrectionBaseline["items"][number];

function editedAmount(value: string | undefined, original: number) {
  return value === "" ? "未入力" : formatYen(value === undefined ? original : Number(value));
}

function EditableValue({
  label,
  action,
  value,
  disabled,
  children,
}: {
  label: string;
  action: string;
  value: ReactNode;
  disabled?: boolean;
  children: ReactNode;
}) {
  const [editing, setEditing] = useState(false);
  const input = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const restore = useRef(false);
  useEffect(() => {
    if (editing)
      input.current?.querySelector<HTMLElement>("[data-edit-focus], input, select")?.focus();
    else if (restore.current) button.current?.focus();
  }, [editing]);
  return (
    <div className={styles.editableValue}>
      <div>
        <div className={styles.valueLabel}>{label}</div>
        {editing ? (
          <div ref={input}>{children}</div>
        ) : (
          <div className={styles.valueText}>{value}</div>
        )}
      </div>
      <button
        ref={button}
        className="icon-button"
        type="button"
        aria-label={editing ? action.replace(/を編集$/, "の入力を閉じる") : action}
        aria-expanded={editing}
        disabled={disabled}
        onClick={() => {
          restore.current = editing;
          setEditing(!editing);
        }}
      >
        {editing ? <X aria-hidden="true" size={16} /> : <Pencil aria-hidden="true" size={16} />}
      </button>
    </div>
  );
}

function MemberWeightFields({
  members,
  values,
  onChange,
  firstInput,
}: {
  members: Household["members"];
  values: Record<string, string>;
  onChange: (value: Record<string, string>) => void;
  firstInput?: RefObject<HTMLInputElement | null>;
}) {
  return (
    <div className={styles.weights}>
      {members.map(({ id, displayName }, index) => (
        <label key={id}>
          {displayName}
          <input
            ref={index === 0 ? firstInput : undefined}
            type="number"
            inputMode="numeric"
            min={0}
            max={correctionWeightMax}
            step={1}
            value={values[id] ?? "0"}
            onChange={(event) => onChange({ ...values, [id]: event.currentTarget.value })}
          />
        </label>
      ))}
    </div>
  );
}

function hasFormerMember(item: DetailItem, members: Household["members"]) {
  return item.memberAllocations.some(
    ({ memberId, weight }) => weight > 0 && !members.some(({ id }) => id === memberId),
  );
}

function PurchaseItemFields({
  item,
  draft,
  household,
  change,
  memberName,
  disabled,
  bulkActive,
  allowItemReplacement,
  metadataOnly,
  allowCategory,
}: {
  item: DetailItem;
  metadataOnly: boolean;
  allowCategory: boolean;
  allowItemReplacement: boolean;
  bulkActive: boolean;
  draft: NonNullable<DetailDraft["items"]>[string];
  household: Household;
  change: (patch: NonNullable<DetailDraft["items"]>[string]) => void;
  memberName: (id: string) => string;
  disabled: boolean;
}) {
  const draftCategory = draft.categoryId ?? item.categoryId ?? "";
  const categories = categoryOptions(household.categories).filter(
    ({ id, archived }) => !archived || id === draftCategory,
  );
  const unavailableCategory = draftCategory && !categories.some(({ id }) => id === draftCategory);
  const measure = draft.measure ?? recordedMeasureFields(item);
  const amounts = draft.weights
    ? Object.entries(draft.weights).filter(([, weight]) => Number(weight) > 0)
    : item.memberAllocations
        .filter(({ amountYen }) => amountYen !== 0)
        .map(({ memberId, amountYen }) => [memberId, formatYen(amountYen)] as const);
  const formerMember = hasFormerMember(item, household.members);
  const weights =
    draft.weights ??
    Object.fromEntries(
      household.members.map(({ id }) => [
        id,
        String(item.memberAllocations.find(({ memberId }) => memberId === id)?.weight ?? 0),
      ]),
    );
  const itemName = draft.name ?? item.name;
  return (
    <div className={styles.detailRows}>
      <EditableValue
        label="品名"
        action={item.name + "の品名を編集"}
        value={itemName || "未入力"}
        disabled={disabled}
      >
        <input
          aria-label={item.name + "の品名"}
          type="text"
          maxLength={240}
          value={itemName}
          onChange={(event) => change({ name: event.currentTarget.value })}
        />
      </EditableValue>
      {allowCategory && (
        <EditableValue
          label="カテゴリ"
          action={item.name + "のカテゴリを編集"}
          value={
            categories.find(({ id }) => id === draftCategory)?.label ??
            (unavailableCategory ? "登録時のカテゴリ" : "未分類")
          }
          disabled={disabled}
        >
          <select
            aria-label={item.name + "のカテゴリ"}
            value={draftCategory}
            onChange={(event) => change({ categoryId: event.currentTarget.value })}
          >
            <option value="">未分類</option>
            {unavailableCategory && <option value={draftCategory}>登録時のカテゴリ</option>}
            {categories.map(({ id, label }) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </EditableValue>
      )}
      {!metadataOnly && (
        <>
          <EditableValue
            label="金額"
            action={item.name + "の金額を編集"}
            value={editedAmount(draft.amount, item.amountYen)}
            disabled={disabled}
          >
            <div className={styles.amount}>
              <input
                aria-label={item.name + "の金額"}
                type="number"
                inputMode="numeric"
                min={-MAX_YEN}
                max={MAX_YEN}
                step={1}
                value={draft.amount ?? String(item.amountYen)}
                onChange={(event) => change({ amount: event.currentTarget.value })}
              />
              <button
                type="button"
                className="button button-soft"
                aria-label={item.name + "の金額の正負を切り替える"}
                onClick={() => {
                  const amount = draft.amount ?? String(item.amountYen);
                  change({
                    amount: amount.startsWith("-") ? amount.slice(1) : "-" + (amount || "0"),
                  });
                }}
              >
                ±
              </button>
            </div>
          </EditableValue>
          {allowItemReplacement && (
            <EditableValue
              label="数量・印字単価"
              action={item.name + "の数量・印字単価を編集"}
              value={displayMeasureFields(measure)}
              disabled={disabled}
            >
              <PurchaseMeasureFields
                label={item.name}
                value={measure}
                onChange={(next) => change({ measure: next })}
              />
            </EditableValue>
          )}
          {bulkActive ? (
            <div className={styles.valueLabel}>負担割合は全品目の設定を使用</div>
          ) : formerMember ? (
            <div className={styles.valueLabel}>
              負担
              <div className={styles.valueText}>
                {amounts.map(([id, value]) => memberName(id ?? "") + " " + value).join(" / ") ||
                  "負担額なし"}
              </div>
              <small>退会したメンバーの負担は変更できません。</small>
            </div>
          ) : (
            <EditableValue
              label={draft.weights ? "負担割合" : "負担"}
              action={item.name + "の負担割合を編集"}
              value={
                amounts.length
                  ? amounts.map(([id, value]) => memberName(id ?? "") + " " + value).join(" / ")
                  : "負担額なし"
              }
              disabled={disabled}
            >
              <MemberWeightFields
                members={household.members}
                values={weights}
                onChange={(value) => change({ weights: value })}
              />
            </EditableValue>
          )}
        </>
      )}
    </div>
  );
}

function AddedItemFields({
  index,
  item,
  itemKey,
  household,
  inheritsWeights,
  change,
  remove,
}: {
  index: number;
  itemKey: string;
  item: NonNullable<DetailDraft["additions"]>[number]["item"];
  household: Household;
  inheritsWeights: boolean;
  change: (patch: Partial<NonNullable<DetailDraft["additions"]>[number]["item"]>) => void;
  remove: () => void;
}) {
  const label = "追加品目 " + (index + 1);
  return (
    <fieldset className={styles.itemCard} data-correction-addition={itemKey}>
      <legend>{label}</legend>
      <div className={measureStyles.inputs}>
        <label>
          品名
          <input
            aria-label={label + "の品名"}
            maxLength={240}
            value={item.name ?? ""}
            onChange={(event) => change({ name: event.currentTarget.value })}
          />
        </label>
        <label>
          金額
          <input
            aria-label={label + "の金額"}
            type="number"
            inputMode="numeric"
            min={-MAX_YEN}
            max={MAX_YEN}
            step={1}
            value={item.amount ?? ""}
            onChange={(event) => change({ amount: event.currentTarget.value })}
          />
        </label>
        <label>
          カテゴリ
          <select
            aria-label={label + "のカテゴリ"}
            value={item.categoryId ?? ""}
            onChange={(event) => change({ categoryId: event.currentTarget.value })}
          >
            <option value="">未分類</option>
            {categoryOptions(household.categories)
              .filter(({ archived }) => !archived)
              .map(({ id, label: categoryLabel }) => (
                <option key={id} value={id}>
                  {categoryLabel}
                </option>
              ))}
          </select>
        </label>
      </div>
      <details>
        <summary>数量・印字単価</summary>
        <PurchaseMeasureFields
          label={label}
          value={item.measure ?? recordedMeasureFields({})}
          onChange={(measure) => change({ measure })}
        />
      </details>
      {!inheritsWeights && (
        <>
          <label className={styles.choice}>
            <input
              type="checkbox"
              checked={item.weights !== undefined}
              onChange={(event) =>
                change({
                  weights: event.currentTarget.checked
                    ? Object.fromEntries(household.members.map(({ id }) => [id, "0"]))
                    : undefined,
                })
              }
            />
            負担割合を指定
          </label>
          {item.weights && (
            <MemberWeightFields
              members={household.members}
              values={item.weights}
              onChange={(weights) => change({ weights })}
            />
          )}
        </>
      )}
      <button className={`text-button ${styles.removeAddition}`} type="button" onClick={remove}>
        {label}を外す
      </button>
    </fieldset>
  );
}

export function RecordedCorrectionFields({
  baseline,
  payer,
  household,
  draft,
  onChange,
  memberName,
  disabled,
  allowItemReplacement = false,
  metadataOnly = false,
}: {
  baseline: EditableCorrectionBaseline;
  allowItemReplacement?: boolean;
  metadataOnly?: boolean;
  payer: RecordedPayer;
  household: Household;
  draft: DetailDraft;
  onChange: (patch: Partial<DetailDraft>) => void;
  memberName: (id: string) => string;
  disabled: boolean;
}) {
  const newItemSection = useRef<HTMLElement>(null);
  const addItem = useRef<HTMLButtonElement>(null);
  const firstBulkWeight = useRef<HTMLInputElement>(null);
  const { day, time } = recordedDateFields(baseline);
  const items = metadataOnly
    ? baseline.items.filter(({ cancelled }) => !cancelled)
    : baseline.items;
  const currentPayer = draft.payer ?? payerValue(payer);
  const originalPayer = payerValue(payer);
  const bulkBlocked =
    baseline.items.some((item) => hasFormerMember(item, household.members)) ||
    household.members.length < 1;
  const extraPayer =
    originalPayer.startsWith("member:") &&
    !household.members.some(({ id }) => "member:" + id === originalPayer);
  return (
    <fieldset className={styles.detailFields} disabled={disabled} aria-label="訂正する項目">
      {!metadataOnly && (
        <section aria-label="会計" className={styles.detailRows}>
          <EditableValue
            label="店舗"
            action="店舗を編集"
            value={(draft.merchant ?? baseline.merchant) || "未登録"}
            disabled={disabled}
          >
            <input
              aria-label="店舗"
              type="text"
              maxLength={240}
              value={draft.merchant ?? baseline.merchant}
              onChange={(event) => onChange({ merchant: event.currentTarget.value })}
            />
          </EditableValue>
          <EditableValue
            label="日付"
            action="日付を編集"
            value={(draft.day ?? day) || "未入力"}
            disabled={disabled}
          >
            <input
              aria-label="日付"
              type="date"
              value={draft.day ?? day}
              onChange={(event) => onChange({ day: event.currentTarget.value })}
            />
          </EditableValue>
          <EditableValue
            label="時刻"
            action="時刻を編集"
            value={(draft.time ?? time) || "未登録"}
            disabled={disabled}
          >
            <PurchaseTimeInput
              label="時刻"
              showLabel={false}
              value={draft.time ?? time}
              onChange={(nextTime) => onChange({ time: nextTime })}
            />
          </EditableValue>
          <EditableValue
            label="支払元"
            action="支払元を編集"
            value={
              currentPayer === "shared"
                ? "共用"
                : currentPayer.startsWith("member:")
                  ? memberName(currentPayer.slice(7))
                  : "未確認"
            }
            disabled={disabled}
          >
            <select
              aria-label="支払元"
              value={currentPayer}
              onChange={(event) => onChange({ payer: event.currentTarget.value })}
            >
              {currentPayer === "unknown" && (
                <option value="unknown" disabled>
                  未確認
                </option>
              )}
              {extraPayer && (
                <option value={originalPayer}>{memberName(originalPayer.slice(7))}</option>
              )}
              {household.members.map(({ id, displayName }) => (
                <option key={id} value={"member:" + id}>
                  {displayName}
                </option>
              ))}
              <option value="shared">共用</option>
            </select>
          </EditableValue>
        </section>
      )}
      <section className={styles.itemSection} aria-label="品目" ref={newItemSection}>
        <h3>品目</h3>
        {!metadataOnly && !bulkBlocked && baseline.items.length > 1 && (
          <button
            className={`text-button ${styles.bulkWeights}`}
            type="button"
            aria-expanded={Boolean(draft.allWeights)}
            onClick={() => {
              if (draft.allWeights) {
                onChange({ allWeights: undefined });
                return;
              }
              onChange({
                allWeights: Object.fromEntries(household.members.map(({ id }) => [id, "0"])),
              });
              requestAnimationFrame(() => firstBulkWeight.current?.focus());
            }}
          >
            {draft.allWeights ? "品目別の負担割合に戻す" : "全品目の負担割合を揃える"}
          </button>
        )}
        {!metadataOnly && draft.allWeights && (
          <fieldset className={styles.allocations}>
            <legend>全品目に適用する負担割合</legend>
            <MemberWeightFields
              members={household.members}
              values={draft.allWeights}
              firstInput={firstBulkWeight}
              onChange={(allWeights) => onChange({ allWeights })}
            />
          </fieldset>
        )}
        {items.map((item) => {
          const fields = (
            <PurchaseItemFields
              item={item}
              allowItemReplacement={allowItemReplacement}
              allowCategory={!metadataOnly || baseline.canCancelItems === true}
              metadataOnly={metadataOnly}
              bulkActive={Boolean(draft.allWeights)}
              draft={draft.items?.[item.id] ?? {}}
              household={household}
              memberName={memberName}
              disabled={disabled}
              change={(value) =>
                onChange({
                  items: { ...draft.items, [item.id]: { ...draft.items?.[item.id], ...value } },
                })
              }
            />
          );
          return items.length === 1 ? (
            <div key={item.id} className={styles.itemCard}>
              {fields}
            </div>
          ) : (
            <details key={item.id} className={styles.itemCard}>
              <summary>
                <span>{draft.items?.[item.id]?.name || item.name}</span>
                <strong>{editedAmount(draft.items?.[item.id]?.amount, item.amountYen)}</strong>
              </summary>
              {fields}
            </details>
          );
        })}
        {!metadataOnly &&
          draft.additions?.map(({ key, item }, index) => (
            <AddedItemFields
              key={key}
              index={index}
              item={item}
              itemKey={key}
              household={household}
              inheritsWeights={Boolean(draft.allWeights)}
              change={(patch) =>
                onChange({
                  additions: draft.additions?.map((addition) =>
                    addition.key === key ? { key, item: { ...item, ...patch } } : addition,
                  ),
                })
              }
              remove={() => {
                const remaining = draft.additions?.filter((addition) => addition.key !== key);
                onChange({ additions: remaining?.length ? remaining : undefined });
                requestAnimationFrame(() => addItem.current?.focus());
              }}
            />
          ))}
        {allowItemReplacement && baseline.items.length + (draft.additions?.length ?? 0) < 100 && (
          <button
            className="button button-soft"
            type="button"
            ref={addItem}
            onClick={() => {
              const key = makeIdempotencyKey();
              onChange({ additions: [...(draft.additions ?? []), { key, item: {} }] });
              requestAnimationFrame(() =>
                newItemSection.current
                  ?.querySelector<HTMLInputElement>(
                    `[data-correction-addition="${CSS.escape(key)}"] input`,
                  )
                  ?.focus(),
              );
            }}
          >
            <Plus size={16} aria-hidden="true" /> 品目を追加
          </button>
        )}
      </section>
    </fieldset>
  );
}
