import { z } from "zod";

import type { Household } from "../../../shared/api";
import type {
  CorrectionDetailPatch,
  EditableCorrectionBaseline,
} from "../api/correct-recorded-purchase";
import type { RecordedPayer } from "../model/recorded-purchase-correction";

import { categoryOptions } from "../../../entities/household";
import {
  correctionEffectiveBurden,
  ItemMetadataDetails,
  type PurchaseItemMetadataChange,
  purchaseCategoryLabel,
  type CorrectionPreview,
} from "../../../entities/purchase";
import { formatYen } from "../../../shared/lib";
import {
  displayMeasureFields,
  recordedDateFields,
  recordedMeasureFields,
} from "../model/detail-correction";

import styles from "./correct-recorded-purchase-form.module.css";

const cancellationPreview = z.object({
  effectiveBurdenChanges: z.array(correctionEffectiveBurden),
});

function Difference({ label, from, to }: { label: string; from: string; to: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>
        {from} → {to}
      </dd>
    </div>
  );
}

export function RecordedCorrectionDetails({
  baseline,
  payer,
  patch,
  change,
  categories,
  memberName,
}: {
  baseline: EditableCorrectionBaseline;
  payer: RecordedPayer;
  patch: CorrectionDetailPatch;
  change?: CorrectionPreview["changes"][number];
  categories: Household["categories"];
  memberName: (id: string) => string;
}) {
  const current = recordedDateFields(baseline);
  const cancelled = baseline.items.find(({ id }) => id === patch.cancelItemId);
  const items = patch.items;
  const cancellationBurdens = cancelled
    ? cancellationPreview.safeParse(change?.proposed).data?.effectiveBurdenChanges
    : undefined;
  const newDate =
    patch.occurredAt &&
    recordedDateFields({
      ...baseline,
      occurredAt: patch.occurredAt,
      datePrecision: "DATE_TIME",
    });
  const labeledCategories = categoryOptions(categories);
  const category = (id: string | null) => purchaseCategoryLabel(labeledCategories, id);
  const pay = (value: RecordedPayer) =>
    value.kind === "MEMBER"
      ? memberName(value.memberId)
      : value.kind === "SHARED"
        ? "共用"
        : "未確認";
  return (
    <div className={styles.itemSection}>
      {cancelled && (
        <p>
          {cancelled.name}（{formatYen(cancelled.amountYen)}）を取り消す
        </p>
      )}
      <dl className={styles.summary}>
        {patch.merchant !== undefined && (
          <Difference
            label="店舗"
            from={baseline.merchant || "未登録"}
            to={patch.merchant || "未登録"}
          />
        )}
        {(patch.occurredOn || patch.occurredAt) && (
          <Difference
            label="日時"
            from={current.time ? current.day + " " + current.time : current.day}
            to={patch.occurredOn ?? (newDate ? newDate.day + " " + newDate.time : "")}
          />
        )}
        {patch.payer && <Difference label="支払元" from={pay(payer)} to={pay(patch.payer)} />}
        {change && (cancelled || change.before_yen !== change.after_yen) && (
          <Difference
            label="合計"
            from={formatYen(change.before_yen)}
            to={formatYen(change.after_yen)}
          />
        )}
      </dl>
      {cancellationBurdens && (
        <dl className={styles.summary} aria-label="会計の負担額">
          {cancellationBurdens
            .filter(({ beforeYen, afterYen }) => beforeYen !== afterYen)
            .map(({ memberId, displayName, beforeYen, afterYen }) => (
              <Difference
                key={memberId}
                label={(displayName ?? memberName(memberId)) + "の負担"}
                from={formatYen(beforeYen)}
                to={formatYen(afterYen)}
              />
            ))}
        </dl>
      )}
      {patch.allMemberAllocations && (
        <dl className={styles.summary}>
          <div>
            <dt>全品目に適用する負担割合</dt>
            <dd>
              {patch.allMemberAllocations
                .map(({ memberId, weight }) => memberName(memberId) + " " + weight)
                .join(" / ")}
            </dd>
          </div>
        </dl>
      )}
      {patch.itemReplacement?.items.map((item, index) => {
        const original = baseline.items.find(({ id }) => id === item.item_id);
        if (!original) {
          return (
            <section
              className={styles.itemCard}
              aria-label={item.name + "の追加"}
              key={"added-" + index}
            >
              <h3>{item.name}を追加</h3>
              <dl className={styles.summary}>
                <div>
                  <dt>金額</dt>
                  <dd>{formatYen(item.amount_yen)}</dd>
                </div>
                <div>
                  <dt>カテゴリ</dt>
                  <dd>{category(item.category_id)}</dd>
                </div>
                {(item.quantity || item.printed_unit_price) && (
                  <div>
                    <dt>数量・印字単価</dt>
                    <dd>
                      {displayMeasureFields(
                        recordedMeasureFields({
                          quantity: item.quantity,
                          printedUnitPrice: item.printed_unit_price,
                        }),
                      )}
                    </dd>
                  </div>
                )}
                <div>
                  <dt>負担割合</dt>
                  <dd>
                    {item.member_allocations
                      .map(({ member_id, weight }) => memberName(member_id) + " " + weight)
                      .join(" / ") || "日付に対応する既定値"}
                  </dd>
                </div>
              </dl>
            </section>
          );
        }
        if (item.quantity === undefined && item.printed_unit_price === undefined) return null;
        return (
          <section
            className={styles.itemCard}
            aria-label={original.name + "の数量・印字単価"}
            key={original.id}
          >
            <h3>{original.name}</h3>
            <dl className={styles.summary}>
              <Difference
                label="数量・印字単価"
                from={displayMeasureFields(recordedMeasureFields(original))}
                to={displayMeasureFields(
                  recordedMeasureFields({
                    quantity: item.quantity === undefined ? original.quantity : item.quantity,
                    printedUnitPrice:
                      item.printed_unit_price === undefined
                        ? original.printedUnitPrice
                        : item.printed_unit_price,
                  }),
                )}
              />
            </dl>
          </section>
        );
      })}
      {items?.map((item) => {
        const original = baseline.items.find(({ id }) => id === item.id);
        if (!original) return null;
        return (
          <section className={styles.itemCard} aria-label={original.name} key={item.id}>
            <h3>{original.name}</h3>
            <dl className={styles.summary}>
              {item.name !== undefined && (
                <Difference label="品名" from={original.name} to={item.name} />
              )}
              {item.categoryId !== undefined && (
                <Difference
                  label="カテゴリ"
                  from={category(original.categoryId)}
                  to={category(item.categoryId)}
                />
              )}
              {item.amountYen !== undefined && (
                <Difference
                  label="金額"
                  from={formatYen(original.amountYen)}
                  to={formatYen(item.amountYen)}
                />
              )}
              {item.memberAllocations && (
                <Difference
                  label="負担割合"
                  from={
                    original.memberAllocations
                      .map(({ memberId, weight }) => memberName(memberId) + " " + weight)
                      .join(" / ") || "未登録"
                  }
                  to={item.memberAllocations
                    .map(({ memberId, weight }) => memberName(memberId) + " " + weight)
                    .join(" / ")}
                />
              )}
            </dl>
          </section>
        );
      })}
    </div>
  );
}

export function RecordedSettlementImpact({ preview }: { preview: CorrectionPreview }) {
  const settledBefore = new Map(preview.settlement_before.map((row) => [row.member_id, row]));
  const settledAfter = new Map(preview.settlement_after.map((row) => [row.member_id, row]));
  const changedSettlements = [
    ...new Set([...settledBefore.keys(), ...settledAfter.keys()]),
  ].flatMap((id) => {
    const before = settledBefore.get(id);
    const after = settledAfter.get(id);
    if (
      (before?.amount_yen ?? 0) === (after?.amount_yen ?? 0) &&
      (before?.burden_yen ?? 0) === (after?.burden_yen ?? 0)
    )
      return [];
    return [{ id, before, after }];
  });
  const beforeShared = preview.shared_before_yen ?? 0;
  const afterShared = preview.shared_after_yen ?? 0;
  return (
    <section className={styles.itemSection} aria-label="精算への影響">
      <h3>精算への影響</h3>
      {changedSettlements.length || beforeShared !== afterShared ? (
        <dl className={styles.summary}>
          {changedSettlements.flatMap(({ id, before, after }) => {
            const label = after?.display_name ?? before?.display_name ?? "メンバー";
            return [
              ...(before?.amount_yen !== after?.amount_yen
                ? [
                    <Difference
                      key={id + "-net"}
                      label={label + "の差引"}
                      from={formatYen(before?.amount_yen ?? 0)}
                      to={formatYen(after?.amount_yen ?? 0)}
                    />,
                  ]
                : []),
              ...(before?.burden_yen !== after?.burden_yen
                ? [
                    <Difference
                      key={id + "-burden"}
                      label={label + "の負担額"}
                      from={formatYen(before?.burden_yen ?? 0)}
                      to={formatYen(after?.burden_yen ?? 0)}
                    />,
                  ]
                : []),
            ];
          })}
          {beforeShared !== afterShared && (
            <Difference
              label="共用の差引"
              from={formatYen(beforeShared)}
              to={formatYen(afterShared)}
            />
          )}
        </dl>
      ) : (
        <span>精算額に変更はありません。</span>
      )}
    </section>
  );
}

export type PreparedDetails =
  | { kind: "patch"; patch: CorrectionDetailPatch }
  | {
      kind: "metadata";
      changes: PurchaseItemMetadataChange[];
      beforeYen: number;
      afterYen: number;
    };

export function RecordedCorrectionSummary({
  baseline,
  payer,
  details,
  preview,
  reason,
  categories,
  memberName,
}: Omit<Parameters<typeof RecordedCorrectionDetails>[0], "change" | "patch"> & {
  details: PreparedDetails;
  preview: CorrectionPreview;
  reason: string;
}) {
  return (
    <div className={styles.itemSection}>
      {details.kind === "metadata" ? (
        <>
          <dl className={styles.summary}>
            <Difference
              label="合計"
              from={formatYen(details.beforeYen)}
              to={formatYen(details.afterYen)}
            />
          </dl>
          <ItemMetadataDetails changes={details.changes} categories={categoryOptions(categories)} />
        </>
      ) : (
        <RecordedCorrectionDetails
          baseline={baseline}
          payer={payer}
          patch={details.patch}
          change={preview.changes[0]}
          categories={categories}
          memberName={memberName}
        />
      )}
      <RecordedSettlementImpact preview={preview} />
      <dl className={styles.summary}>
        <div>
          <dt>訂正理由</dt>
          <dd>{reason}</dd>
        </div>
      </dl>
    </div>
  );
}
