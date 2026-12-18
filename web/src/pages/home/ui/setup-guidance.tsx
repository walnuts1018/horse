import { Link } from "@tanstack/react-router";

import type { Household } from "../../../shared/api";

import styles from "./setup-guidance.module.css";

export function SetupGuidance({ household }: { household: Household }) {
  const poolsConfigured = household.pools.some(
    (pool) => !pool.__typename.startsWith("Unconfigured"),
  );
  const defaultAllocationConfigured =
    household.defaultAllocation.length > 0 &&
    household.defaultAllocation.every((allocation) => allocation.weight > 0);
  const steps = [
    !poolsConfigured && {
      action: "負担グループを設定",
      tab: "accounts" as const,
      hash: "pool-settings",
    },
    household.accounts.length === 0 && {
      action: "支払い方法を登録",
      tab: "accounts" as const,
      hash: "payment-source-settings",
    },
    !defaultAllocationConfigured && {
      action: "標準の負担割合を設定",
      tab: "allocation" as const,
      hash: "default-allocation-settings",
    },
  ] as const;
  if (!steps.some(Boolean)) return null;

  return (
    <section className={`panel ${styles.panel}`} aria-labelledby="setup-guidance-title">
      <h2 id="setup-guidance-title">初期設定</h2>
      <div className={styles.actions}>
        {steps.map((step) =>
          step ? (
            <Link
              key={step.hash}
              className="button button-soft"
              to="/households/$householdId/settings"
              params={{ householdId: household.id }}
              search={{ tab: step.tab }}
              hash={step.hash}
            >
              {step.action}
            </Link>
          ) : null,
        )}
      </div>
    </section>
  );
}
