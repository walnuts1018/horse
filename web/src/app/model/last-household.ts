import { readOfflineDraftScope } from "./offline-draft-scope";

type StorageReader = Pick<Storage, "getItem">;
type StorageWriter = Pick<Storage, "setItem">;

// オフライン下書きの設定はログアウト時に消すため、家計簿の選択は本人別に保存する。
const key = (viewerId: string) => `horse:last-household:v1:${viewerId}`;

export function readLastHousehold(viewerId: string, storage?: StorageReader) {
  try {
    const current = storage ?? window.localStorage;
    const remembered = current.getItem(key(viewerId));
    if (remembered && remembered.length <= 200 && remembered.trim() === remembered)
      return remembered;
    // 既存のオフライン下書き設定を初回だけ参照する。別のログインの家計簿は使わない。
    const offline = readOfflineDraftScope(current);
    return offline?.memberId === viewerId ? offline.householdId : undefined;
  } catch {
    return undefined;
  }
}

export function rememberHousehold(viewerId: string, householdId: string, storage?: StorageWriter) {
  try {
    (storage ?? window.localStorage).setItem(key(viewerId), householdId);
  } catch {
    // 保存が拒否されても、開いている家計簿は利用できる。
  }
}

export function chooseHousehold(
  available: readonly { id: string }[],
  preferred: string | undefined,
) {
  return available.find(({ id }) => id === preferred)?.id ?? available[0]?.id;
}
