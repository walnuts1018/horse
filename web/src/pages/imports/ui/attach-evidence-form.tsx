import { Dialog } from "@base-ui/react/dialog";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link2 } from "lucide-react";
import { useRef, useState } from "react";

import { purchaseOccurredAtLabel, readLinkablePurchases } from "../../../entities/purchase";
import { errorMessage, formatYen } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";
import { attachStoredDocument, type StoredDocumentReference } from "../api/stored-documents";

export function AttachEvidenceForm({
  householdId,
  document,
  disabled,
  onLinked,
}: {
  householdId: string;
  document: StoredDocumentReference;
  disabled: boolean;
  onLinked: (duplicate: boolean) => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [rationale, setRationale] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);

  const purchases = useInfiniteQuery({
    queryKey: ["linkable-purchases", householdId, search],
    queryFn: ({ pageParam }) => readLinkablePurchases(householdId, search, pageParam, 25),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => (page.hasNextPage ? (page.after ?? undefined) : undefined),
    enabled: open,
    gcTime: 0,
  });
  const choices = purchases.data?.pages
    .flatMap(({ purchases: page }) => page)
    .filter(({ reviewStatus }) => reviewStatus === "PENDING" || reviewStatus === "CONFIRMED");
  const selectedPurchase = choices?.find(({ id }) => id === selected);

  async function attach() {
    if (saving.current || !selectedPurchase) return;
    saving.current = true;
    setPending(true);
    setError("");
    try {
      const result = await attachStoredDocument(
        householdId,
        document.id,
        selectedPurchase.id,
        rationale.trim(),
      );
      await onLinked(result.duplicate);
      setOpen(false);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      saving.current = false;
      setPending(false);
    }
  }

  return (
    <Dialog.Root
      open={open}
      disablePointerDismissal={pending}
      onOpenChange={(next) => {
        if (saving.current) return;
        setOpen(next);
        if (next) {
          setSearch("");
          setRationale("");
          setSelected(null);
          setError("");
        }
      }}
    >
      <Dialog.Trigger type="button" className="button button-soft" disabled={disabled}>
        <Link2 size={16} aria-hidden="true" /> 会計に添付
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup">
          <div className="dialog-header">
            <Dialog.Title>会計に添付</Dialog.Title>
          </div>
          <Dialog.Description className="evidence-inline-text">{document.name}</Dialog.Description>
          {open && (
            <div className="inline-evidence-form">
              <form
                className="evidence-search-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  const value = new FormData(event.currentTarget).get("search");
                  setSearch(typeof value === "string" ? value.trim() : "");
                  setSelected(null);
                }}
              >
                <label>
                  会計を検索
                  <input type="search" name="search" defaultValue={search} readOnly={pending} />
                </label>
                <button type="submit" className="button button-soft" disabled={pending}>
                  検索
                </button>
              </form>
              {purchases.isPending && <output>会計を読み込み中…</output>}
              {purchases.isError && (
                <>
                  <InlineError message={errorMessage(purchases.error)} />
                  <button
                    type="button"
                    className="text-button"
                    onClick={() => void purchases.refetch()}
                  >
                    再試行
                  </button>
                </>
              )}
              {!!choices?.length && (
                <fieldset className="evidence-attach-choices" disabled={pending}>
                  <legend>添付先</legend>
                  {choices.map((purchase) => (
                    <label key={purchase.id}>
                      <input
                        type="radio"
                        name="evidence-attach-purchase"
                        checked={selected === purchase.id}
                        onChange={() => setSelected(purchase.id)}
                      />
                      <span>
                        <strong>{purchase.merchant || "店舗不明"}</strong>
                        <small>
                          {purchaseOccurredAtLabel(purchase.occurredAt, purchase.datePrecision)} ·{" "}
                          {formatYen(purchase.totalYen)}
                        </small>
                      </span>
                    </label>
                  ))}
                </fieldset>
              )}
              {!purchases.isPending && !purchases.isError && !choices?.length && (
                <p>該当する会計はありません。</p>
              )}
              {purchases.hasNextPage && (
                <button
                  type="button"
                  className="button button-soft"
                  disabled={pending || purchases.isFetchingNextPage}
                  onClick={() => void purchases.fetchNextPage()}
                >
                  {purchases.isFetchingNextPage ? "読み込み中…" : "さらに表示"}
                </button>
              )}
              {selectedPurchase && (
                <label>
                  関連付けの理由(任意)
                  <input
                    value={rationale}
                    maxLength={2000}
                    readOnly={pending}
                    onChange={(event) => setRationale(event.target.value)}
                  />
                </label>
              )}
              {error && <InlineError message={error} />}
              <div className="confirm-dialog-actions">
                <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button
                  type="button"
                  className="button button-primary"
                  disabled={pending || !selectedPurchase}
                  onClick={() => void attach()}
                >
                  {pending ? "添付中…" : "添付する"}
                </button>
              </div>
            </div>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
