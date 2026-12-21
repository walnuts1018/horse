import type { SettlementRecordSharedDepositMutation } from "../../../shared/api";

type SharedDepositInput = SettlementRecordSharedDepositMutation["variables"]["input"];

type FundingMutationInput = Omit<SharedDepositInput, "description"> & {
  poolId: string;
  sourceAccountId?: string;
  destinationAccountId?: string;
};

type TransferMutationInput = {
  householdId: string;
  fromMemberId: string;
  toMemberId: string;
  paymentAccountId: string | null;
  destinationAccountId: string | null;
  amountYen: number;
  occurredAt: string;
  description: string;
  idempotencyKey: string;
};

export type FundingIntent = {
  idempotencyKey: string;
  input: SharedDepositInput | FundingMutationInput;
};

export type TransferIntentInput = TransferMutationInput &
  ({ kind: "REPAYMENT"; loanId: string } | { kind: "ADVANCE" | "LOAN" | "GIFT" });

export type TransferIntent = {
  idempotencyKey: string;
  input: TransferIntentInput;
};

export type SettlementIntentScope = {
  viewerId: string;
  householdId: string;
};

function storageKey(scope: SettlementIntentScope, operation: string, subjectId = "") {
  if (!scope.viewerId || !scope.householdId) throw new Error("ログインし直してください");
  // Older keys lack the requesting user's identity; they cannot be retried safely.
  return `horse:settlement:v2:${JSON.stringify([scope.viewerId, scope.householdId, operation, subjectId])}`;
}

function readIntent(key: string): unknown {
  const value = window.localStorage.getItem(key);
  if (!value) return null;
  try {
    return JSON.parse(value) as unknown;
  } catch {
    window.localStorage.removeItem(key);
    return null;
  }
}

function writeIntent(key: string, intent: FundingIntent | TransferIntent) {
  window.localStorage.setItem(key, JSON.stringify(intent));
}

function isFundingIntent(value: unknown): value is FundingIntent {
  if (
    value === null ||
    typeof value !== "object" ||
    !("idempotencyKey" in value) ||
    typeof value.idempotencyKey !== "string" ||
    !("input" in value)
  ) {
    return false;
  }
  const input = value.input;
  return (
    input !== null &&
    typeof input === "object" &&
    "householdId" in input &&
    typeof input.householdId === "string" &&
    "memberId" in input &&
    typeof input.memberId === "string" &&
    ("poolId" in input
      ? typeof input.poolId === "string" && !("description" in input)
      : !("description" in input) ||
        input.description === null ||
        typeof input.description === "string") &&
    "amountYen" in input &&
    typeof input.amountYen === "number" &&
    "occurredAt" in input &&
    typeof input.occurredAt === "string" &&
    "idempotencyKey" in input &&
    typeof input.idempotencyKey === "string" &&
    (!("sourceAccountId" in input) || typeof input.sourceAccountId === "string") &&
    (!("destinationAccountId" in input) || typeof input.destinationAccountId === "string")
  );
}

function isTransferIntent(value: unknown): value is TransferIntent {
  if (
    value === null ||
    typeof value !== "object" ||
    !("idempotencyKey" in value) ||
    typeof value.idempotencyKey !== "string" ||
    !("input" in value)
  ) {
    return false;
  }
  const input = value.input;
  return (
    input !== null &&
    typeof input === "object" &&
    "householdId" in input &&
    typeof input.householdId === "string" &&
    "fromMemberId" in input &&
    typeof input.fromMemberId === "string" &&
    "toMemberId" in input &&
    typeof input.toMemberId === "string" &&
    "amountYen" in input &&
    typeof input.amountYen === "number" &&
    "occurredAt" in input &&
    typeof input.occurredAt === "string" &&
    "description" in input &&
    typeof input.description === "string" &&
    "idempotencyKey" in input &&
    typeof input.idempotencyKey === "string" &&
    "paymentAccountId" in input &&
    (typeof input.paymentAccountId === "string" || input.paymentAccountId === null) &&
    "destinationAccountId" in input &&
    (typeof input.destinationAccountId === "string" || input.destinationAccountId === null) &&
    "kind" in input &&
    (input.kind === "REPAYMENT" ||
      input.kind === "ADVANCE" ||
      input.kind === "LOAN" ||
      input.kind === "GIFT") &&
    (input.kind !== "REPAYMENT" || ("loanId" in input && typeof input.loanId === "string"))
  );
}

export function getFundingIntent(scope: SettlementIntentScope, memberId: string) {
  const intent = readIntent(storageKey(scope, "funding", memberId));
  return isFundingIntent(intent) &&
    intent.input.householdId === scope.householdId &&
    intent.input.memberId === memberId &&
    intent.input.idempotencyKey === intent.idempotencyKey
    ? intent
    : null;
}

export function saveFundingIntent(
  scope: SettlementIntentScope,
  memberId: string,
  intent: FundingIntent,
) {
  writeIntent(storageKey(scope, "funding", memberId), intent);
}

export function clearFundingIntent(scope: SettlementIntentScope, memberId: string) {
  window.localStorage.removeItem(storageKey(scope, "funding", memberId));
}

export function getTransferIntent(scope: SettlementIntentScope) {
  const intent = readIntent(storageKey(scope, "transfer"));
  return isTransferIntent(intent) &&
    intent.input.householdId === scope.householdId &&
    intent.input.idempotencyKey === intent.idempotencyKey
    ? intent
    : null;
}

export function saveTransferIntent(scope: SettlementIntentScope, intent: TransferIntent) {
  writeIntent(storageKey(scope, "transfer"), intent);
}

export function clearTransferIntent(scope: SettlementIntentScope, expectedKey?: string) {
  const key = storageKey(scope, "transfer");
  if (expectedKey !== undefined && getTransferIntent(scope)?.idempotencyKey !== expectedKey) return;
  window.localStorage.removeItem(key);
}
