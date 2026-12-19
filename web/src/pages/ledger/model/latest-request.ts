/**
 * 非同期リクエストの世代を管理する。
 * 同じ画面で条件を切り替えると複数のリクエストが並行するため、最新の世代だけを画面へ反映する。
 */
export class LatestRequest {
  #sequence = 0;

  begin(): number {
    this.#sequence += 1;
    return this.#sequence;
  }

  isCurrent(requestId: number): boolean {
    return requestId === this.#sequence;
  }

  /** 進行中のリクエストをすべて無効化する。 */
  invalidate(): void {
    this.#sequence += 1;
  }
}
