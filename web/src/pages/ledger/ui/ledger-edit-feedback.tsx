import type { useLedgerPurchaseEditor } from "../model/use-ledger-purchase-editor";

import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";

export function LedgerEditFeedback({
  editor,
}: {
  editor: ReturnType<typeof useLedgerPurchaseEditor>;
}) {
  const { conflict, editError, purchaseSaveState, setEditError } = editor;
  if (!conflict && !editError) return null;
  return (
    <div className="ledger-edit-feedback">
      {editError && <InlineError message={editError} />}
      {conflict && (
        <section className="panel conflict-panel" aria-live="polite">
          <div>
            <b>{conflict.label}が別の更新を受けています</b>
            <span>あなたの変更: {conflict.localValue}</span>
            <span>最新の記録: {conflict.serverValue}</span>
          </div>
          <div className="conflict-actions">
            <button
              className="button button-soft"
              type="button"
              disabled={purchaseSaveState === "saving"}
              onClick={() =>
                void conflict.discard().catch((reason) => setEditError(errorMessage(reason)))
              }
            >
              最新の記録を使う
            </button>
            <button
              className="button button-primary"
              type="button"
              disabled={purchaseSaveState === "saving"}
              onClick={() =>
                void conflict.retry().catch((reason) => setEditError(errorMessage(reason)))
              }
            >
              自分の変更を再適用
            </button>
          </div>
        </section>
      )}
    </div>
  );
}
