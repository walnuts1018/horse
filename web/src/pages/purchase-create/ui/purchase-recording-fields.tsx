import { Popover } from "@base-ui/react/popover";
import { ChevronDown } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import type { Household, PurchaseMemberWeight, PurchaseRecordingInput } from "../../../shared/api";
import type { PurchaseDraftItem } from "../../../shared/lib";

import { formatYen } from "../../../shared/lib";
import { previewPurchaseMemberWeights, sumPurchaseMemberYen } from "../model/purchase-recording";

import styles from "./purchase-recording-fields.module.css";

export type MemberAllocationPresentation = {
  defaults?: readonly PurchaseMemberWeight[];
  defaultLabel?: string;
};

export function MemberAllocationEditor({
  title,
  members,
  allocations,
  defaults,
  defaultLabel = "既定",
  amounts,
  itemOverrides,
  suggestedWeights,
  onChange,
}: MemberAllocationPresentation & {
  title: string;
  members: Household["members"];
  allocations?: PurchaseMemberWeight[];
  amounts: readonly number[];
  itemOverrides?: readonly (readonly PurchaseMemberWeight[] | undefined)[];
  suggestedWeights?: PurchaseMemberWeight[];
  onChange: (allocations: PurchaseMemberWeight[] | undefined) => void;
}) {
  const [edit, setEdit] = useState<Record<string, string> | null>(null);
  const [open, setOpen] = useState(false);
  const explicit = Boolean(allocations?.length);
  const effective = explicit ? allocations : defaults;
  const mismatchId = useId();
  const editableAmounts = amounts.filter((_, index) => !itemOverrides?.[index]?.length);
  const editableTotal = editableAmounts.reduce((sum, amount) => sum + amount, 0);
  const zeroAmounts = amounts.every((amount) => amount === 0);
  const shares = sumPurchaseMemberYen(amounts, effective, itemOverrides);
  const displayedShares = members.flatMap(({ id, displayName }) =>
    shares.has(id) ? [{ id, displayName, yen: formatYen(shares.get(id)) }] : [],
  );
  const summary = displayedShares.map(({ displayName, yen }) => `${displayName} ${yen}`).join("・");
  const firstAmount = useRef<HTMLInputElement>(null);
  const editing = edit !== null;
  useEffect(() => {
    if (editing) firstAmount.current?.focus();
  }, [editing]);
  const clearEditor = () => setEdit(null);
  const apply = (weights: PurchaseMemberWeight[] | undefined) => {
    onChange(weights);
    clearEditor();
    setOpen(false);
  };
  const absoluteTotal = Math.abs(editableTotal);
  const targets = members.map(({ id }) => ({ memberId: id, yen: Number(edit?.[id] ?? 0) }));
  const editsSum = targets.reduce((sum, { yen }) => sum + yen, 0);
  const preview = edit ? previewPurchaseMemberWeights(editableAmounts, targets) : undefined;
  const mismatch = preview && !preview.exact;
  return (
    <Popover.Root
      open={open}
      onOpenChange={(value) => {
        setOpen(value);
        clearEditor();
      }}
    >
      <Popover.Trigger
        type="button"
        className={`allocation-chip ${styles.trigger}`}
        aria-label={`${title} (${zeroAmounts ? defaultLabel : summary || defaultLabel})`}
        disabled={!members.length}
      >
        <span className={styles.summary}>
          {displayedShares.length && !zeroAmounts
            ? displayedShares.map(({ id, displayName, yen }) => (
                <span className={styles.share} key={id}>
                  <span>{displayName}</span> <b>{yen}</b>
                </span>
              ))
            : defaultLabel}
        </span>
        <ChevronDown size={12} aria-hidden />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner sideOffset={6} className="floating-positioner">
          <Popover.Popup className={`allocation-popup ${styles.popup}`}>
            <Popover.Title>{title}</Popover.Title>
            {members.map(({ id, displayName }) => (
              <div className="allocation-option" key={id}>
                <span>{displayName}</span>
                <b>{shares.has(id) ? formatYen(shares.get(id)) : "—"}</b>
              </div>
            ))}
            {edit && (
              <div className={styles.amounts}>
                {members.map(({ id, displayName }, index) => (
                  <label className={`allocation-option ${styles.editRow}`} key={id}>
                    <span>{displayName}</span>
                    <span className={`number-field ${styles.numberField}`}>
                      <input
                        ref={index === 0 ? firstAmount : undefined}
                        type="text"
                        aria-label={`${displayName}の負担額`}
                        inputMode="numeric"
                        value={edit[id] ?? ""}
                        onChange={(event) => {
                          const value = event.target.value.normalize("NFKC");
                          if (/^\d{0,13}$/.test(value)) setEdit({ ...edit, [id]: value });
                        }}
                      />
                      <small>円</small>
                    </span>
                  </label>
                ))}
                <output>
                  {formatYen(editsSum)} / {formatYen(absoluteTotal)}
                  {mismatch && (
                    <span id={mismatchId} className={styles.mismatch}>
                      円単位で丸めると
                      {members
                        .map(
                          ({ id, displayName }) =>
                            `${displayName} ${formatYen(preview.shares.get(id) ?? 0)}`,
                        )
                        .join("・")}
                      になります。指定額に合わせるには、品目ごとの負担額を変更してください。
                    </span>
                  )}
                </output>
                <button
                  type="button"
                  className="button button-primary"
                  aria-describedby={mismatch ? mismatchId : undefined}
                  disabled={!preview?.exact}
                  onClick={() => {
                    if (preview?.exact) apply(preview.weights);
                  }}
                >
                  適用
                </button>
              </div>
            )}
            <div className={styles.actions}>
              <button
                type="button"
                className="text-button"
                onClick={() => apply(members.map(({ id }) => ({ memberId: id, weight: 1 })))}
              >
                均等
              </button>
              {absoluteTotal > 0 && !edit && (
                <button
                  type="button"
                  className="text-button"
                  onClick={() => {
                    const starting = sumPurchaseMemberYen(editableAmounts, effective);
                    setEdit(
                      Object.fromEntries(
                        members.map(({ id }) => {
                          const value = (starting.get(id) ?? 0) * Math.sign(editableTotal);
                          return [id, value >= 0 ? String(value) : ""];
                        }),
                      ),
                    );
                  }}
                >
                  円額を指定
                </button>
              )}
              {suggestedWeights && (
                <button
                  type="button"
                  className="text-button"
                  onClick={() => apply(suggestedWeights)}
                >
                  前回と同じ
                </button>
              )}
              {explicit && (
                <button type="button" className="text-button" onClick={() => apply(undefined)}>
                  {defaultLabel}に戻す
                </button>
              )}
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

export function PurchaseRecordingFields({
  members,
  recording,
  defaults,
  suggestedPayer,
  suggestedWeights,
  items,
  pendingAmount,
  onChange,
}: {
  members: Household["members"];
  recording: PurchaseRecordingInput;
  defaults?: readonly PurchaseMemberWeight[];
  suggestedPayer?: PurchaseRecordingInput["payer"];
  suggestedWeights?: PurchaseMemberWeight[];
  items: readonly PurchaseDraftItem[];
  pendingAmount: number;
  onChange: (patch: Partial<PurchaseRecordingInput>) => void;
}) {
  const payer = recording.payer;
  const payerValue =
    payer?.kind === "MEMBER" ? `member:${payer.memberId}` : (payer?.kind ?? "UNKNOWN");
  const suggestionLabel =
    suggestedPayer?.kind === "SHARED"
      ? "共用口座"
      : members.find(
          ({ id }) => suggestedPayer?.kind === "MEMBER" && suggestedPayer.memberId === id,
        )?.displayName;
  return (
    <section className={`panel purchase-meta-form ${styles.fields}`} aria-label="支払いと負担">
      <label>
        <span>支払い元</span>
        <select
          aria-label="支払い元"
          value={payerValue}
          onChange={(event) => {
            const value = event.target.value;
            if (value === "SHARED" || value === "UNKNOWN") onChange({ payer: { kind: value } });
            else if (value.startsWith("member:"))
              onChange({ payer: { kind: "MEMBER", memberId: value.slice("member:".length) } });
          }}
        >
          <option value="UNKNOWN">未確認</option>
          {members.map(({ id, displayName }) => (
            <option value={`member:${id}`} key={id}>
              {displayName}
            </option>
          ))}
          <option value="SHARED">共用口座</option>
        </select>
      </label>
      <div className={styles.allocation}>
        <span>負担額</span>
        <MemberAllocationEditor
          title="会計の負担額"
          members={members}
          allocations={recording.memberAllocations}
          defaults={defaults}
          suggestedWeights={suggestedWeights}
          amounts={[...items.map(({ amount }) => Number(amount)), pendingAmount]}
          itemOverrides={items.map(({ memberAllocations }) => memberAllocations)}
          onChange={(memberAllocations) => onChange({ memberAllocations })}
        />
      </div>
      {suggestedPayer && suggestionLabel && (!payer || payer.kind === "UNKNOWN") && (
        <button
          type="button"
          className={`allocation-chip ${styles.suggestedPayer}`}
          onClick={() => onChange({ payer: suggestedPayer })}
        >
          前回: {suggestionLabel}
        </button>
      )}
    </section>
  );
}
