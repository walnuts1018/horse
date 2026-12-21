import type { Household, PurchaseItem } from "../../../shared/api";

import { formatYen } from "../../../shared/lib";

const percentage = new Intl.NumberFormat("ja-JP", {
  style: "percent",
  maximumFractionDigits: 1,
});

function formatShare(weight: number, totalWeight: number) {
  const ratio = weight / totalWeight;
  if (ratio > 0 && ratio < 0.001) return "0.1%未満";
  if (weight < totalWeight && ratio > 0.999) return "99.9%超";
  return percentage.format(ratio);
}

export function LedgerItemBurden({
  item,
  members,
  usesMemberBurden,
  recorded = false,
}: {
  item: PurchaseItem;
  members: Household["members"];
  usesMemberBurden: boolean;
  recorded?: boolean;
}) {
  const shares = item.memberAllocations ?? [];
  const totalWeight = shares.reduce((sum, { weight }) => sum + weight, 0);
  if (totalWeight <= 0) {
    if (usesMemberBurden) {
      return item.amountYen === 0 ? null : <span className="ledger-item-burden">負担未設定</span>;
    }
    if (!item.allocations.length) return null;
    return (
      <span className="ledger-item-burden">
        {item.allocations
          .map(({ poolName, weight }) =>
            item.allocations.length === 1 ? poolName : `${poolName} ${weight}`,
          )
          .join(" / ")}
      </span>
    );
  }

  return (
    <span className="ledger-item-burden">
      {recorded && <span className="ledger-item-burden-label">登録時の負担</span>}
      {shares.map(({ memberId, weight, amountYen }) => (
        <span className="ledger-item-burden-share" key={memberId}>
          <span className="ledger-item-burden-name">
            {members.find(({ id }) => id === memberId)?.displayName ?? "メンバー"}
          </span>{" "}
          <span className="ledger-item-burden-values">
            {formatShare(weight, totalWeight)}
            {item.amountYen !== 0 && `（${formatYen(amountYen)}）`}
          </span>
        </span>
      ))}
    </span>
  );
}
