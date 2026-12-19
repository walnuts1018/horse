export const offlineDraftScopeStorageKey = "horse:offline-draft-scope:v1";

export type OfflineDraftScope = {
  version: 1;
  memberId: string;
  householdId: string;
  accounts?: Array<{ id: string; name: string }>;
  members?: Array<{ id: string; name: string }>;
};

function isId(value: unknown): value is string {
  return (
    typeof value === "string" && value === value.trim() && value.length > 0 && value.length <= 200
  );
}

function parseNamedIds(values: unknown) {
  return Array.isArray(values)
    ? values.flatMap((value: unknown) =>
        value &&
        typeof value === "object" &&
        "id" in value &&
        isId(value.id) &&
        "name" in value &&
        typeof value.name === "string"
          ? [{ id: value.id, name: value.name }]
          : [],
      )
    : undefined;
}

export function parseOfflineDraftScope(value: string | null): OfflineDraftScope | undefined {
  if (!value) return undefined;
  try {
    const parsed: unknown = JSON.parse(value);
    if (
      !parsed ||
      typeof parsed !== "object" ||
      !("version" in parsed) ||
      parsed.version !== 1 ||
      !("memberId" in parsed) ||
      !isId(parsed.memberId) ||
      !("householdId" in parsed) ||
      !isId(parsed.householdId)
    )
      return undefined;
    const accounts = parseNamedIds("accounts" in parsed ? parsed.accounts : undefined);
    const members = parseNamedIds("members" in parsed ? parsed.members : undefined);
    return {
      version: 1,
      memberId: parsed.memberId,
      householdId: parsed.householdId,
      ...(accounts && { accounts }),
      ...(members && { members }),
    };
  } catch {
    return undefined;
  }
}

export function readOfflineDraftScope(storage?: Pick<Storage, "getItem">) {
  try {
    return parseOfflineDraftScope(
      (storage ?? window.localStorage).getItem(offlineDraftScopeStorageKey),
    );
  } catch {
    return undefined;
  }
}

export function writeOfflineDraftScope(
  memberId: string,
  householdId: string,
  storage: Pick<Storage, "setItem"> | undefined = undefined,
  accounts?: readonly { id: string; name: string }[],
  members?: readonly { id: string; name: string }[],
) {
  if (!isId(memberId) || !isId(householdId)) return false;
  try {
    (storage ?? window.localStorage).setItem(
      offlineDraftScopeStorageKey,
      JSON.stringify({
        version: 1,
        memberId,
        householdId,
        ...(accounts && { accounts: accounts.map(({ id, name }) => ({ id, name })) }),
        ...(members && { members: members.map(({ id, name }) => ({ id, name })) }),
      } satisfies OfflineDraftScope),
    );
    return true;
  } catch {
    return false;
  }
}

export function clearOfflineDraftScope(storage?: Pick<Storage, "removeItem">) {
  try {
    (storage ?? window.localStorage).removeItem(offlineDraftScopeStorageKey);
  } catch {
    // Storageが利用できない場合はオフライン下書きを開かない。
  }
}
