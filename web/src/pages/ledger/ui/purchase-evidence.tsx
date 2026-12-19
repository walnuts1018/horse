import type { PurchaseEvidence as PurchaseEvidenceEntry } from "../api/purchase-evidence";

import { householdMemberId, type Household, type Purchase } from "../../../shared/api";
import { isRecord } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";

// 同一の原本・品目・範囲で一意になるキーを組み立てる(添字は使わない)
const evidenceEntryKey = (entry: PurchaseEvidenceEntry) =>
  [
    entry.documentId,
    entry.itemId ?? "purchase",
    entry.region
      ? `p${entry.region.page}:${entry.region.top}:${entry.region.left}:${entry.region.bottom}:${entry.region.right}`
      : "full",
  ].join("-");

export function PurchaseEvidence({
  purchase,
  members,
  evidence,
  error,
  highlightedItemId,
  onHighlightItem,
}: {
  purchase: Purchase;
  members: Household["members"];
  evidence: PurchaseEvidenceEntry[];
  error: string;
  highlightedItemId: string | null;
  onHighlightItem: (itemId: string | null) => void;
}) {
  if (evidence.length === 0 && !error) return null;

  return (
    <section className="panel ledger-evidence-panel">
      <div className="panel-heading">
        <div>
          <h3>{evidence.length}件</h3>
        </div>
      </div>
      {error && <InlineError message={error} />}
      {evidence.map((entry) => {
        const linkedItem = purchase.items.find((item) => item.id === entry.itemId);
        const observation = isRecord(entry.observation) ? entry.observation : {};
        const rationale = typeof observation.rationale === "string" ? observation.rationale : null;
        const paymentIdentifier = isRecord(observation.paymentIdentifier)
          ? observation.paymentIdentifier
          : null;
        const userId = paymentIdentifier?.usedByMemberId;
        const userName =
          typeof userId === "string"
            ? (members.find(({ id }) => id === householdMemberId(userId))?.displayName ??
              "登録時のメンバー")
            : null;
        const contentUrl = `/documents/${encodeURIComponent(entry.documentId)}/content`;
        return (
          <div className="ledger-evidence-entry" key={evidenceEntryKey(entry)}>
            <a href={contentUrl} target="_blank" rel="noreferrer">
              {entry.sourceKind} · {linkedItem?.name ?? "購入全体"}を開く
            </a>
            {rationale && <p>{rationale}</p>}
            {typeof paymentIdentifier?.label === "string" && (
              <span>
                {paymentIdentifier.label}
                {userName && ` · 利用者 ${userName}`}
              </span>
            )}
            {entry.mimeType.startsWith("image/") && (
              <div className="evidence-image-stage">
                <img src={contentUrl} alt={`${entry.sourceKind}の原本`} />
                {entry.region && (
                  <button
                    type="button"
                    className={`evidence-region ${highlightedItemId === entry.itemId ? "evidence-region-selected" : ""}`}
                    style={{
                      top: `${entry.region.top * 100}%`,
                      left: `${entry.region.left * 100}%`,
                      width: `${(entry.region.right - entry.region.left) * 100}%`,
                      height: `${(entry.region.bottom - entry.region.top) * 100}%`,
                    }}
                    aria-label={`${linkedItem?.name ?? "購入"}の原本位置`}
                    onClick={() => onHighlightItem(entry.itemId ?? null)}
                  />
                )}
              </div>
            )}
            {entry.mimeType === "application/pdf" && (
              <iframe
                className="evidence-pdf-preview"
                title="証拠原本"
                src={contentUrl}
                sandbox="allow-same-origin"
              />
            )}
            {linkedItem && <span>品目 {linkedItem.name}</span>}
          </div>
        );
      })}
    </section>
  );
}
