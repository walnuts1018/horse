import { Dialog } from "@base-ui/react/dialog";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link2 } from "lucide-react";
import { useId, useRef, useState } from "react";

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
  const searchInput = useRef<HTMLInputElement>(null);
  const choicesHeading = useRef<HTMLLegendElement>(null);
  const selectionHelpId = useId();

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
        <Dialog.Popup className="panel dialog-popup" initialFocus={searchInput}>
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
                  const keyword = typeof value === "string" ? value.trim() : "";
                  if (keyword !== search) {
                    setSearch(keyword);
                    setSelected(null);
                  }
                }}
              >
                <label>
                  会計を検索
                  <input
                    ref={searchInput}
                    type="search"
                    name="search"
                    defaultValue={search}
                    readOnly={pending}
                  />
                </label>
                <button type="submit" className="button button-soft" disabled={pending}>
                  検索
                </button>
              </form>
              {search && (
                <button
                  type="button"
                  className="text-button evidence-clear-search"
                  disabled={pending}
                  onClick={() => {
                    setSearch("");
                    setSelected(null);
                    if (searchInput.current) {
                      searchInput.current.value = "";
                      searchInput.current.focus();
                    }
                  }}
                >
                  検索条件を解除
                </button>
              )}
              {purchases.isPending && <output>会計を読み込み中…</output>}
              {purchases.isError && !choices?.length && (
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
                  <legend ref={choicesHeading} tabIndex={-1}>
                    添付先
                  </legend>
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
                          {formatYen(purchase.totalYen)} ·{" "}
                          {purchase.reviewStatus === "PENDING" ? "未確認" : "確定"}
                        </small>
                      </span>
                    </label>
                  ))}
                </fieldset>
              )}
              {!purchases.isPending && !purchases.isError && !choices?.length && (
                <p>該当する会計はありません。</p>
              )}
              {purchases.isFetchNextPageError && (
                <InlineError message="続きの会計を読み込めませんでした。" />
              )}
              {purchases.hasNextPage && (
                <button
                  type="button"
                  className="button button-soft"
                  disabled={pending || purchases.isFetchingNextPage}
                  onClick={() => void purchases.fetchNextPage()}
                >
                  {purchases.isFetchingNextPage
                    ? "読み込み中…"
                    : purchases.isFetchNextPageError
                      ? "再試行"
                      : "さらに表示"}
                </button>
              )}
              {selectedPurchase && (
                <label>
                  関連付けの理由(任意)
                  <textarea
                    rows={2}
                    value={rationale}
                    maxLength={2000}
                    readOnly={pending}
                    onChange={(event) => setRationale(event.target.value)}
                  />
                </label>
              )}
              {error && <InlineError message={error} />}
              {!selectedPurchase && (
                <span id={selectionHelpId} className="sr-only">
                  添付先の会計を選んでください。
                </span>
              )}
              <div className="confirm-dialog-actions">
                <Dialog.Close type="button" className="button button-soft" disabled={pending}>
                  キャンセル
                </Dialog.Close>
                <button
                  type="button"
                  className="button button-primary"
                  disabled={pending}
                  aria-disabled={!selectedPurchase || pending}
                  aria-describedby={selectedPurchase ? undefined : selectionHelpId}
                  onClick={() => {
                    if (selectedPurchase) void attach();
                    else (choicesHeading.current ?? searchInput.current)?.focus();
                  }}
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
