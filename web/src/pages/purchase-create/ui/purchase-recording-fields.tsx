import { Popover } from "@base-ui/react/popover";
import { ChevronDown } from "lucide-react";
import { useState } from "react";

import type { Household, PurchaseMemberWeight, PurchaseRecordingInput } from "../../../shared/api";
import type { PurchaseDraftItem } from "../../../shared/lib";

import { formatYen } from "../../../shared/lib";
import { maxMemberWeight, splitPurchaseMemberYen } from "../model/purchase-recording";

import styles from "./purchase-recording-fields.module.css";

export type MemberAllocationPresentation = {
  defaults?: readonly PurchaseMemberWeight[];
  defaultLabel?: string;
};

const weightDivisor = (a: number, b: number): number => (b ? weightDivisor(b, a % b) : a);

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
  const shares = new Map<string, number>();
  let editableTotal = 0;
  for (const [index, amount] of amounts.entries()) {
    const override = itemOverrides?.[index];
    if (!override?.length) editableTotal += amount;
    for (const [memberId, yen] of splitPurchaseMemberYen(
      amount,
      override?.length ? override : effective,
    ))
      shares.set(memberId, (shares.get(memberId) ?? 0) + yen);
  }
  const summary = members
    .filter(({ id }) => shares.has(id))
    .map(({ id, displayName }) => `${displayName} ${formatYen(shares.get(id))}`)
    .join("・");
  const clearEditor = () => setEdit(null);
  const apply = (weights: PurchaseMemberWeight[] | undefined) => {
    onChange(weights);
    clearEditor();
    setOpen(false);
  };
  const draftValues = members.map(({ id }) => Number(edit?.[id] ?? 0));
  const absoluteTotal = Math.abs(editableTotal);
  const editsSum = draftValues.reduce((sum, value) => sum + value, 0);
  const weightScale = draftValues.reduce(weightDivisor, 0) || 1;
  const validEdit =
    absoluteTotal > 0 &&
    editsSum === absoluteTotal &&
    draftValues.every(
      (value) => Number.isInteger(value) && value >= 0 && value / weightScale <= maxMemberWeight,
    );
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
        className="allocation-chip"
        aria-label={`${title} (${summary || defaultLabel})`}
        disabled={!members.length}
      >
        <span className="allocation-label">{summary || defaultLabel}</span>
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
                {members.map(({ id, displayName }) => (
                  <label className="allocation-option" key={id}>
                    <span>{displayName}</span>
                    <span className="number-field">
                      <input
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
                </output>
                <button
                  type="button"
                  className="button button-primary"
                  disabled={!validEdit}
                  onClick={() =>
                    apply(
                      members.flatMap(({ id }, index) => {
                        const weight = (draftValues[index] ?? 0) / weightScale;
                        return weight > 0 ? [{ memberId: id, weight }] : [];
                      }),
                    )
                  }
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
                    const starting = splitPurchaseMemberYen(absoluteTotal, effective);
                    setEdit(
                      Object.fromEntries(
                        members.map(({ id }) => [id, String(starting.get(id) ?? 0)]),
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
