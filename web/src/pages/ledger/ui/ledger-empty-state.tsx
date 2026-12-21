export function LedgerEmptyState({
  noun,
  search,
  hasFilters,
  onClearSearch,
  onClearFilters,
  onAdd,
  inReviewQueue = false,
}: {
  noun: "会計" | "品目";
  search: string;
  hasFilters: boolean;
  onClearSearch: () => void;
  onClearFilters: () => void;
  onAdd?: () => void;
  inReviewQueue?: boolean;
}) {
  const hasCriteria = Boolean(search) || hasFilters;
  return (
    <div className="panel empty-state ledger-empty-state">
      <p>
        {search
          ? `「${search}」に一致する${noun}はありません`
          : inReviewQueue
            ? "未確認の会計はありません"
            : hasFilters
              ? `条件に一致する${noun}はありません`
              : `まだ${noun}がありません`}
      </p>
      <div>
        {search && (
          <button className="button button-soft" type="button" onClick={onClearSearch}>
            検索語を消す
          </button>
        )}
        {hasFilters && (
          <button className="button button-soft" type="button" onClick={onClearFilters}>
            絞り込みを解除
          </button>
        )}
        {!hasCriteria && !inReviewQueue && onAdd && (
          <button className="button button-primary" type="button" onClick={onAdd}>
            買い物を追加
          </button>
        )}
      </div>
    </div>
  );
}
