export function LoadingState({
  label = "読み込んでいます",
  compact = false,
}: {
  label?: string;
  compact?: boolean;
}) {
  // output要素は暗黙にrole="status"を持ち、読み上げ環境へ読み込み中であることを通知できる。
  return (
    <output className={compact ? "loading-inline" : "loading-screen"}>
      <span className="loading-dot" aria-hidden="true" />
      {label}
    </output>
  );
}
