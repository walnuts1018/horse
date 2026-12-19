import { errorMessage } from "../../../shared/lib";

/**
 * 競合後に最新の記録と一覧を読み直し、取得できた場合だけapplyへ渡す。
 * 呼び出し元は保存や競合解決のハンドラなので、ここで例外を投げると未処理のrejectになる。失敗はreportErrorで画面へ伝える。
 */
export async function loadConflictBaseline<T>({
  readLatest,
  refresh,
  apply,
  reportError,
  fallbackMessage,
}: {
  readLatest: () => Promise<T | null | undefined>;
  refresh: () => void | Promise<void>;
  apply: (latest: T) => void;
  reportError: (message: string) => void;
  fallbackMessage: string;
}): Promise<void> {
  try {
    const latest = await readLatest();
    await refresh();
    if (latest) apply(latest);
    else reportError(fallbackMessage);
  } catch (reason) {
    reportError(`${errorMessage(reason)}（最新の記録を取得できませんでした）`);
  }
}
