import { Popover } from "@base-ui/react/popover";
import { ChevronDown } from "lucide-react";

import type { Household, PurchaseMemberWeight, PurchaseRecordingInput } from "../../../shared/api";

import { maxMemberWeight } from "../model/purchase-recording";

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
  onChange,
}: MemberAllocationPresentation & {
  title: string;
  members: Household["members"];
  allocations?: PurchaseMemberWeight[];
  onChange: (allocations: PurchaseMemberWeight[] | undefined) => void;
}) {
  const explicit = Boolean(allocations?.length);
  const effective = explicit ? allocations : defaults;
  const weights = new Map(effective?.map(({ memberId, weight }) => [memberId, weight]));
  const summary = members
    .filter(({ id }) => (weights.get(id) ?? 0) > 0)
    .map(({ id, displayName }) => `${displayName} ${weights.get(id)}`)
    .join(" : ");
  const summaryText = explicit
    ? summary || "未設定"
    : summary
      ? `${defaultLabel} · ${summary}`
      : defaultLabel;

  return (
    <Popover.Root>
      <Popover.Trigger
        type="button"
        className="allocation-chip"
        aria-label={`${title} (${summaryText})`}
        disabled={!members.length}
      >
        <span className="allocation-label">{summaryText}</span>
        <ChevronDown size={12} aria-hidden />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner sideOffset={6} className="floating-positioner">
          <Popover.Popup className={`allocation-popup ${styles.popup}`}>
            <Popover.Title>{title}</Popover.Title>
            {members.map(({ id, displayName }) => (
              <label className="allocation-option" key={id}>
                <span>{displayName}</span>
                <span className="number-field">
                  <input
                    type="text"
                    inputMode="numeric"
                    value={weights.get(id) ?? ""}
                    onChange={(event) => {
                      const rawWeight = event.target.value.normalize("NFKC");
                      if (!/^\d*$/.test(rawWeight)) return;
                      const weight = Number(rawWeight);
                      if (!Number.isInteger(weight) || weight > maxMemberWeight) return;
                      const next = new Map(weights);
                      next.set(id, weight);
                      onChange(
                        members.flatMap((member) =>
                          next.has(member.id)
                            ? [{ memberId: member.id, weight: next.get(member.id) ?? 0 }]
                            : [],
                        ),
                      );
                    }}
                  />
                  <small aria-hidden>比</small>
                </span>
              </label>
            ))}
            <div className={styles.actions}>
              <button
                type="button"
                className="text-button"
                onClick={() => onChange(members.map(({ id }) => ({ memberId: id, weight: 1 })))}
              >
                均等
              </button>
              {explicit && (
                <button type="button" className="text-button" onClick={() => onChange(undefined)}>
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
  onChange,
}: {
  members: Household["members"];
  recording: PurchaseRecordingInput;
  defaults?: readonly PurchaseMemberWeight[];
  onChange: (patch: Partial<PurchaseRecordingInput>) => void;
}) {
  const payer = recording.payer;
  const payerValue =
    payer?.kind === "MEMBER" ? `member:${payer.memberId}` : (payer?.kind ?? "UNKNOWN");
  return (
    <section className={`panel purchase-meta-form ${styles.fields}`} aria-label="支払いと負担">
      <label>
        <span>支払い元</span>
        <select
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
        <span>負担割合</span>
        <MemberAllocationEditor
          title="会計の負担割合"
          members={members}
          allocations={recording.memberAllocations}
          defaults={defaults}
          onChange={(memberAllocations) => onChange({ memberAllocations })}
        />
      </div>
    </section>
  );
}
