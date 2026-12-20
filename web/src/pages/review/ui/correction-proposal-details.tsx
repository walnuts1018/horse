import { z } from "zod";

import type { CorrectionPreview, CorrectionProposal } from "../api/correction-proposals";

import { categoryOptions } from "../../../entities/household";
import {
  correctionEffectiveBurden,
  ItemMetadataDetails,
  listedItemMetadata,
  type previewedItemMetadata,
} from "../../../entities/purchase";
import { householdMemberId, type Household } from "../../../shared/api";
import { formatYen } from "../../../shared/lib";

const conflictLabels: Record<string, string> = {
  stale: "会計が更新されたため、最新の内容で提案し直してください。",
  already_applied: "すでに適用されています。",
  withdrawn: "この提案は取り下げられました。",
  superseded: "新しい提案に差し替えられました。新しい提案を選んでください。",
  multiple_proposals: "変更が重なる提案です。同じ会計から1件だけ選んでください。",
  unsupported_purchase: "この会計は訂正提案から変更できません。",
  recorded_adjustments:
    "調整履歴がある会計です。帳簿の「会計の訂正」で差額の訂正を確認してください。",
  legacy_accounting:
    "旧形式で計上した会計です。帳簿の「会計の訂正」で変更できる項目を確認してください。",
  unknown_payer: "支払元を確定してから訂正してください。",
  replacement_date: "会計日は一括置換できません。帳簿の「会計の訂正」で日付を確認してください。",
  invalid_proposal: "提案された変更の内容を確認してください。",
  cancellation_unavailable: "締め済みまたは統合後の会計は取り消せません。",
  item_metadata_category_unavailable: "会計全体の調整があるため、カテゴリは変更できません。",
  item_metadata_cancelled: "取消済みの品目は編集できません。",
  item_cancellation_unavailable:
    "品目の取消可否が変わりました。帳簿で最新の状態を確認してください。",
};

const when = new Intl.DateTimeFormat("ja-JP", {
  timeZone: "Asia/Tokyo",
  dateStyle: "short",
  timeStyle: "short",
  hourCycle: "h23",
});

export function formatWhen(value: string, dateOnly = false) {
  const parsed = new Date(value);
  if (!Number.isFinite(parsed.getTime())) return "日時不明";
  if (dateOnly) return parsed.toLocaleDateString("ja-JP", { timeZone: "Asia/Tokyo" });
  return when.format(parsed);
}

const payer = z.object({
  kind: z.string(),
  member_id: z.string().nullish(),
  memberId: z.string().nullish(),
  displayName: z.string().nullish(),
});

type Payer = z.infer<typeof payer>;

const stored = z.object({
  payer: payer.nullish(),
  recording: z.object({ payer: payer.nullish() }).nullish(),
  merchant: z.string().optional(),
  occurred_at: z.string().optional(),
  occurredAt: z.string().optional(),
  date_precision: z.string().optional(),
  datePrecision: z.string().optional(),
  cancelled: z.boolean().optional(),
  mcpCancelPatch: z.object({ cancel: z.boolean() }).optional(),
  items: z.array(z.unknown()).optional(),
  effectivePayerBefore: payer.optional(),
  effectivePayerAfter: payer.optional(),
  effectiveBurdenChanges: z.array(correctionEffectiveBurden).optional(),
  cancelledItem: z.object({ name: z.string(), amountYen: z.number() }).optional(),
});
const lineShape = z.object({
  name: z.string(),
  amount_yen: z.number().int().optional(),
  amountYen: z.number().int().optional(),
});
const lineWrapper = z.object({ value: z.unknown() });

function payerIdentity(source: Payer) {
  const kind = source.kind.toUpperCase();
  const id = source.member_id ?? source.memberId;
  return kind === "MEMBER" && id ? householdMemberId(id) : kind;
}

function displayMember(members: Household["members"], id: string, displayName?: string | null) {
  return (
    members.find((member) => member.id === householdMemberId(id))?.displayName ??
    displayName ??
    "登録時のメンバー"
  );
}

function displayPayer(source: Payer, members: Household["members"]) {
  const kind = source.kind.toUpperCase();
  const id = source.member_id ?? source.memberId;
  if (kind === "SHARED") return "共用";
  if (kind === "MEMBER" && id) return displayMember(members, id, source.displayName);
  return "未確認";
}

function details(payload: unknown, members: Household["members"]) {
  const record = stored.safeParse(payload).data;
  if (!record) return null;
  const occurredAt = record.occurred_at ?? record.occurredAt;
  const source = record.recording?.payer ?? record.payer;
  const payerBefore = record.effectivePayerBefore;
  const payerAfter = record.effectivePayerAfter;
  const effectivePayer =
    payerBefore && payerAfter && payerIdentity(payerBefore) !== payerIdentity(payerAfter)
      ? { from: displayPayer(payerBefore, members), to: displayPayer(payerAfter, members) }
      : null;
  const changedBurdens = (record.effectiveBurdenChanges ?? []).filter(
    ({ beforeYen, afterYen }) => beforeYen !== afterYen,
  );
  const lines = record.items?.flatMap((row) => {
    const nested = lineWrapper.safeParse(row).data?.value;
    const line = lineShape.safeParse(nested ?? row).data;
    const yen = line?.amount_yen ?? line?.amountYen;
    return line && yen !== undefined ? [{ name: line.name, yen }] : [];
  });
  return {
    merchant: record.merchant,
    cancelledItem: record.cancelledItem,
    cancelled: record.cancelled === true || record.mcpCancelPatch?.cancel === true,
    occurredAt: occurredAt
      ? formatWhen(occurredAt, (record.date_precision ?? record.datePrecision) === "DATE_ONLY")
      : null,
    payerLabel: source ? displayPayer(source, members) : null,
    effectivePayer,
    changedBurdens,
    lines,
    total: lines?.reduce((sum, line) => sum + line.yen, 0),
  };
}

export function ProposalVersions({
  merchant,
  reason,
  previous,
  proposed,
  members,
  categories,
}: {
  merchant: string;
  reason?: string;
  previous: unknown;
  proposed: unknown;
  members: Household["members"];
  categories: Household["categories"];
}) {
  const metadata = listedItemMetadata(previous, proposed);
  if (metadata !== undefined) {
    return (
      <details className="correction-proposal-versions">
        <summary>提案の内訳</summary>
        {reason && <p>{reason}</p>}
        <ItemMetadataDetails changes={metadata} categories={categoryOptions(categories)} />
      </details>
    );
  }
  const before = details(previous, members);
  const after = details(proposed, members);
  return (
    <details className="correction-proposal-versions">
      <summary>提案の内訳</summary>
      {reason && <p>{reason}</p>}
      <div className="correction-proposal-snapshots">
        {(
          [
            ["変更前", before],
            ["提案", after],
          ] as const
        ).map(([label, snapshot]) => (
          <section key={label}>
            <h4>{label}</h4>
            {snapshot ? (
              <>
                <p>
                  {snapshot.merchant || merchant || "店舗名なし"} ·{" "}
                  {snapshot.occurredAt ?? "日時不明"}
                </p>
                {snapshot.cancelled && <p>会計を取り消す</p>}
                {snapshot.cancelledItem && (
                  <p>
                    {snapshot.cancelledItem.name}（{formatYen(snapshot.cancelledItem.amountYen)}
                    ）を取り消す
                  </p>
                )}
                {snapshot.payerLabel && <p>支払元: {snapshot.payerLabel}</p>}
                {snapshot.lines?.length ? (
                  <ul>
                    {snapshot.lines.map(({ name, yen }, index) => (
                      <li key={index}>
                        <span>{name}</span>
                        <span>{formatYen(yen)}</span>
                      </li>
                    ))}
                  </ul>
                ) : null}
                {snapshot.total !== undefined && <strong>{formatYen(snapshot.total)}</strong>}
              </>
            ) : (
              <p>内訳なし</p>
            )}
          </section>
        ))}
      </div>
    </details>
  );
}

function balanceLabel(amount: number) {
  if (amount === 0) return formatYen(0);
  return `${formatYen(Math.abs(amount))}${amount < 0 ? "支払い" : "受け取り"}`;
}

export function PreviewDetails({
  impact,
  rows,
  members,
  categories,
  itemMetadata,
  onExcludeConflicts,
}: {
  impact: CorrectionPreview;
  rows: readonly CorrectionProposal[];
  members: Household["members"];
  categories: Household["categories"];
  itemMetadata: ReturnType<typeof previewedItemMetadata>;
  onExcludeConflicts?: () => void;
}) {
  const before = new Map(impact.settlement_before.map((row) => [row.member_id, row]));
  const after = new Map(impact.settlement_after.map((row) => [row.member_id, row]));
  const memberIds = [...new Set([...before.keys(), ...after.keys()])];
  const changedBalances = memberIds.flatMap((id) => {
    const old = before.get(id);
    const next = after.get(id);
    const oldAmount = old?.amount_yen ?? 0;
    const nextAmount = next?.amount_yen ?? 0;
    const oldBurden = old?.burden_yen;
    const nextBurden = next?.burden_yen;
    const oldPayment = old?.personal_payments_yen;
    const nextPayment = next?.personal_payments_yen;
    return oldAmount === nextAmount && oldBurden === nextBurden && oldPayment === nextPayment
      ? []
      : [
          {
            id,
            name: next?.display_name ?? old?.display_name,
            oldAmount,
            nextAmount,
            oldBurden,
            nextBurden,
            oldPayment,
            nextPayment,
          },
        ];
  });
  const otherBalances = [
    { name: "共用の繰越金", before: impact.shared_before_yen, after: impact.shared_after_yen },
    { name: "支払元未確認", before: impact.unknown_before_yen, after: impact.unknown_after_yen },
  ].filter(
    (line) => line.before !== undefined && line.after !== undefined && line.before !== line.after,
  );
  const reviews = impact.changes.map((change) => {
    const source = rows.find(({ id }) => change.proposal_ids.includes(id));
    const previous = change.previous ?? source?.previous;
    const proposed = change.proposed ?? source?.proposed;
    const metadata = source ? itemMetadata.get(source.id) : undefined;
    return {
      change,
      source,
      previous,
      proposed,
      metadata,
      old: metadata === undefined ? details(previous, members) : null,
      next: metadata === undefined ? details(proposed, members) : null,
    };
  });
  const cancellations = impact.changes.filter(
    ({ proposed }) => stored.safeParse(proposed).data?.cancelled,
  );
  const hasEffectiveChanges = reviews.some(
    ({ next }) => next?.effectivePayer || next?.changedBurdens.length || next?.cancelledItem,
  );
  return (
    <div className="correction-proposal-preview">
      {impact.conflicts.length > 0 ? (
        <>
          <ul className="correction-proposal-conflicts">
            {impact.conflicts.map(({ proposal_id, reason }) => {
              const row = rows.find(({ id }) => id === proposal_id);
              return (
                <li key={proposal_id}>
                  <strong>{row?.merchant || "この会計"}</strong>
                  {row && <span>{row.reason}</span>}
                  <span>{conflictLabels[reason] ?? "現在の状態では適用できません。"}</span>
                </li>
              );
            })}
          </ul>
          {onExcludeConflicts && (
            <button type="button" className="button button-soft" onClick={onExcludeConflicts}>
              競合した提案を選択から外す
            </button>
          )}
        </>
      ) : (
        <>
          {cancellations.length > 0 && <p>会計{cancellations.length}件を取り消します。</p>}
          <section>
            <h3>未精算額への影響</h3>
            {changedBalances.length || otherBalances.length ? (
              <dl>
                {changedBalances.map((member) => (
                  <div key={member.id}>
                    <dt>{member.name ?? "メンバー"}</dt>
                    <dd>
                      <span>
                        {balanceLabel(member.oldAmount)} → {balanceLabel(member.nextAmount)}
                      </span>
                      {member.oldBurden !== undefined &&
                        member.nextBurden !== undefined &&
                        member.oldBurden !== member.nextBurden && (
                          <small>
                            負担: {formatYen(member.oldBurden)} → {formatYen(member.nextBurden)}
                          </small>
                        )}
                      {member.oldPayment !== undefined &&
                        member.nextPayment !== undefined &&
                        member.oldPayment !== member.nextPayment && (
                          <small>
                            立替: {formatYen(member.oldPayment)} → {formatYen(member.nextPayment)}
                          </small>
                        )}
                    </dd>
                  </div>
                ))}
                {otherBalances.map(({ name, before: old, after: next }) => (
                  <div key={name}>
                    <dt>{name}</dt>
                    <dd>
                      {formatYen(old)} → {formatYen(next)}
                    </dd>
                  </div>
                ))}
              </dl>
            ) : (
              <p>未精算額は変わりません。</p>
            )}
          </section>
          <details open={hasEffectiveChanges || itemMetadata.size > 0 || undefined}>
            <summary>会計ごとの変更</summary>
            <ul className="correction-proposal-changes">
              {reviews.map(({ change, source, previous, proposed, metadata, old, next }) => {
                const payerChange =
                  next?.effectivePayer ??
                  (old?.payerLabel && next?.payerLabel && old.payerLabel !== next.payerLabel
                    ? { from: old.payerLabel, to: next.payerLabel }
                    : null);
                return (
                  <li key={change.purchase_id}>
                    <strong>{change.merchant || "店舗名なし"}</strong>
                    {next?.cancelled && <span>取消</span>}
                    {next?.cancelledItem && (
                      <span>
                        {next.cancelledItem.name}（{formatYen(next.cancelledItem.amountYen)}
                        ）を取り消す
                      </span>
                    )}
                    <span>
                      {formatYen(change.before_yen)} → {formatYen(change.after_yen)}
                    </span>
                    {change.before_occurred_at !== change.after_occurred_at && (
                      <span>
                        {formatWhen(change.before_occurred_at)} →{" "}
                        {formatWhen(change.after_occurred_at)}
                      </span>
                    )}
                    {old?.merchant && next?.merchant && old.merchant !== next.merchant && (
                      <span>
                        {old.merchant} → {next.merchant}
                      </span>
                    )}
                    {payerChange && (
                      <span>
                        支払元: {payerChange.from} → {payerChange.to}
                      </span>
                    )}
                    {next?.changedBurdens.map(({ memberId, displayName, beforeYen, afterYen }) => (
                      <span key={memberId}>
                        {displayMember(members, memberId, displayName)}の負担:{" "}
                        {formatYen(beforeYen)} → {formatYen(afterYen)}
                      </span>
                    ))}
                    {old?.lines && next?.lines && old.lines.length !== next.lines.length && (
                      <span>
                        品目: {old.lines.length}件 → {next.lines.length}件
                      </span>
                    )}
                    {metadata === undefined ? (
                      <ProposalVersions
                        merchant={change.merchant}
                        reason={change.proposal_ids.length === 1 ? source?.reason : undefined}
                        previous={previous}
                        proposed={proposed}
                        members={members}
                        categories={categories}
                      />
                    ) : (
                      <ItemMetadataDetails
                        changes={metadata}
                        categories={categoryOptions(categories)}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          </details>
        </>
      )}
    </div>
  );
}
