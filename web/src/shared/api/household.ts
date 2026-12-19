import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { commitMutation, useRelayEnvironment } from "react-relay";
import {
  Environment,
  Network,
  Observable,
  RecordSource,
  Store,
  type GraphQLTaggedNode,
  type GraphQLResponse,
  type MutationParameters,
} from "relay-runtime";

export type {
  BulkUpdatePurchaseItemsMutation,
  BulkUpdatePurchaseItemsMutation$data,
} from "./__generated__/BulkUpdatePurchaseItemsMutation.graphql";
export type {
  BulkUpdatePurchasesMutation,
  BulkUpdatePurchasesMutation$data,
} from "./__generated__/BulkUpdatePurchasesMutation.graphql";
export type {
  CorrectPurchaseMutation,
  CorrectPurchaseMutation$data,
} from "./__generated__/CorrectPurchaseMutation.graphql";
export type {
  CorrectPurchaseFromStatementMutation,
  CorrectPurchaseFromStatementMutation$data,
} from "./__generated__/CorrectPurchaseFromStatementMutation.graphql";
export type {
  CreateAndPostPurchaseMutation,
  CreateAndPostPurchaseMutation$data,
  CreateAndPostPurchaseMutation$variables,
} from "./__generated__/CreateAndPostPurchaseMutation.graphql";
export type {
  PostPurchaseMutation,
  PostPurchaseMutation$data,
} from "./__generated__/PostPurchaseMutation.graphql";
export type {
  UpdatePurchaseMutation,
  UpdatePurchaseMutation$data,
} from "./__generated__/UpdatePurchaseMutation.graphql";
export type {
  UpdatePurchaseItemMutation,
  UpdatePurchaseItemMutation$data,
  UpdatePurchaseItemMutation$variables,
} from "./__generated__/UpdatePurchaseItemMutation.graphql";

export type SharedPoolSettlementPolicy = "BALANCE_TO_STANDARD" | "REIMBURSE_PERSONAL";
export type PoolFundingShare = { memberId: string; memberName: string; weight: number };
export type PersonalPool = {
  __typename: "PersonalPool";
  id: string;
  name: string;
  defaultShareWeight: number;
  ownerMemberId: string;
  fundingShares: PoolFundingShare[];
  fundingRuleVersion: number;
};
export type SharedPool = {
  __typename: "SharedPool";
  id: string;
  name: string;
  defaultShareWeight: number;
  fundingShares: PoolFundingShare[];
  settlementPolicy: SharedPoolSettlementPolicy;
  fundingRuleVersion: number;
};
export type UnconfiguredPersonalPool = {
  __typename: "UnconfiguredPersonalPool";
  id: string;
  name: string;
  defaultShareWeight: number;
  fundingShares: PoolFundingShare[];
  fundingRuleVersion: number;
};
export type UnconfiguredSharedPool = {
  __typename: "UnconfiguredSharedPool";
  id: string;
  name: string;
  defaultShareWeight: number;
  fundingShares: PoolFundingShare[];
  fundingRuleVersion: number;
};
export type Pool = PersonalPool | SharedPool | UnconfiguredPersonalPool | UnconfiguredSharedPool;

export function isPersonalPool(pool: Pool): pool is PersonalPool | UnconfiguredPersonalPool {
  return pool.__typename === "PersonalPool" || pool.__typename === "UnconfiguredPersonalPool";
}

export function isSharedPool(pool: Pool): pool is SharedPool | UnconfiguredSharedPool {
  return pool.__typename === "SharedPool" || pool.__typename === "UnconfiguredSharedPool";
}
export type Account = {
  id: string;
  name: string;
  kind: string;
  cardLast4?: string | null;
  poolId?: string | null;
};
export type Category = { id: string; name: string; parentId?: string | null; archived?: boolean };
export type Allocation = { poolId: string; poolName: string; weight: number };
export type PurchaseItemAllocation = Allocation & { amountYen: number };
export type Tag = {
  id: string;
  householdId: string;
  name: string;
  archived: boolean;
  revision: number;
};
export type Budget = {
  id: string;
  householdId: string;
  categoryId?: string | null;
  name: string;
  amountYen: number;
  actualYen: number;
  remainingYen: number;
  startsOn: string;
  endsOn?: string | null;
  archived: boolean;
  revision: number;
};
export type RecurringExpense = {
  id: string;
  householdId: string;
  name: string;
  merchant: string;
  amountYen: number;
  currency: string;
  categoryId?: string | null;
  paymentAccountId?: string | null;
  cadence: "WEEKLY" | "MONTHLY" | "YEARLY";
  startsOn: string;
  nextDueOn: string;
  endsOn?: string | null;
  archived: boolean;
  revision: number;
};
export type AccountMovement = {
  id: string;
  householdId: string;
  kind: "TRANSFER" | "CARD_BILL_PAYMENT";
  occurredAt: string;
  fromAccountId: string;
  fromAccount: Account;
  toAccountId: string;
  toAccount: Account;
  amountYen: number;
  currency: string;
  description: string;
  createdAt: string;
};
export type AccountBalance = { accountId: string; balanceYen: number; currency: string };
export type AccountBalanceChangeSource =
  | { __typename: "UnknownBalanceChangeSource" }
  | { id: string; __typename: "AccountOpeningBalance"; account: { id: string; name: string } }
  | { id: string; __typename: "Purchase" }
  | { id: string; __typename: "PurchaseWideCorrection" }
  | { id: string; __typename: "PurchaseItemCorrection" }
  | { id: string; __typename: "CorrectionLedgerEntry" }
  | { id: string; __typename: "FundingLedgerEntry" }
  | { id: string; __typename: "PurchaseLedgerEntry" }
  | { id: string; __typename: "AdvanceTransferLedgerEntry" }
  | { id: string; __typename: "LoanTransferLedgerEntry" }
  | { id: string; __typename: "RepaymentTransferLedgerEntry" }
  | { id: string; __typename: "GiftTransferLedgerEntry" }
  | { id: string; __typename: "AccountMovement" }
  | { id: string; __typename: "AccountIncome" };
export type AccountBalanceChange = {
  occurredAt: string;
  source: AccountBalanceChangeSource;
  description: string;
  changeYen: number;
  balanceYen: number;
};
export type AccountBalanceAnalysis = {
  accountId: string;
  currency: string;
  from: string;
  to: string;
  openingBalanceYen: number;
  closingBalanceYen: number;
  changes: Connection<AccountBalanceChange>;
};
export type AccountIncome = {
  id: string;
  householdId: string;
  accountId: string;
  amountYen: number;
  currency: string;
  occurredAt: string;
  description: string;
  createdAt: string;
};
export type PurchaseItem = {
  id: string;
  name: string;
  amountYen: number;
  remainingRefundableAmountYen: number;
  revision: number;
  quantityNumerator?: string | null;
  quantityDenominator?: string | null;
  quantityUnit?: string | null;
  printedUnitPriceYen?: number | null;
  printedUnitPriceQuantityNumerator?: string | null;
  printedUnitPriceQuantityDenominator?: string | null;
  printedUnitPriceUnit?: string | null;
  effectiveUnitPriceNumeratorYen?: string | null;
  effectiveUnitPriceDenominator?: string | null;
  categoryId?: string | null;
  productVariantId?: string | null;
  allocations: PurchaseItemAllocation[];
  memberAllocations?: Array<{ memberId: string; weight: number; amountYen: number }>;
  tags: Tag[];
};
export type PurchaseDatePrecision = "DATE_TIME" | "DATE_ONLY";
export type PurchaseDatePrecisionValue = PurchaseDatePrecision | "%future added value";
export type PurchaseReviewStatus = "PENDING" | "CONFIRMED" | "REJECTED";
export type LedgerPurchasePayer = {
  kind: "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
  memberId?: string | null;
};
export type Purchase = {
  id: string;
  householdId: string;
  occurredAt: string;
  datePrecision: PurchaseDatePrecisionValue;
  reviewStatus?: PurchaseReviewStatus | "%future added value";
  merchant: string;
  origin: "AI" | "MANUAL" | "UNKNOWN";
  hasEvidence: boolean;
  sourceKinds: string[];
  payer?: LedgerPurchasePayer | null;
  recordedAdjustments?: readonly {
    id: string;
    occurredAt: string;
    amountDeltaYen: number;
    reason: string;
  }[];
  paymentAllocations: PurchasePayment[];
  correctionAmountYen: number;
  correctionCount: number;
  remainingRefundableAmountYen: number;
  corrections?: PurchaseCorrection[];
  items: PurchaseItem[];
  totalYen: number;
  revision: number;
  status: string;
  createdAt: string;
  updatedAt: string;
};
export type PurchaseMemberWeight = { memberId: string; weight: number };
export type PurchaseRecordingInput = {
  payer?: { kind: "MEMBER"; memberId: string } | { kind: "SHARED" | "UNKNOWN"; memberId?: never };
  paymentIdentifier?: string;
  memberAllocations?: PurchaseMemberWeight[];
};
export type CreatePurchaseInput = {
  idempotencyKey: string;
  householdId: string;
  occurredAt: string;
  datePrecision?: PurchaseDatePrecision;
  merchant: string;
  origin?: "AI" | "MANUAL" | "UNKNOWN";
  sourceDocumentId?: string | null;
  sourceReference?: string | null;
  receiptCandidateId?: string | null;
  manualAmountOverrideReason?: string | null;
  paymentAllocations?: PurchasePaymentInput[];
  recording?: PurchaseRecordingInput;
  items: Array<{
    name: string;
    amountYen: number;
    quantityNumerator?: string | null;
    quantityDenominator?: string | null;
    quantityUnit?: string | null;
    printedUnitPriceYen?: number | null;
    printedUnitPriceQuantityNumerator?: string | null;
    printedUnitPriceQuantityDenominator?: string | null;
    printedUnitPriceUnit?: string | null;
    categoryId?: string | null;
    productVariantId?: string | null;
    allocations?: Array<{ poolId: string; weight: number }> | null;
    memberAllocations?: PurchaseMemberWeight[];
  }>;
};
export type PurchasePaymentInput = { paymentAccountId: string; amountYen: number };
export type PurchasePayment = PurchasePaymentInput & {
  account?: Pick<Account, "id" | "name"> | null;
};
export type PurchaseOrigin = "AI" | "MANUAL" | "UNKNOWN";
export type SourceKind = "RECEIPT" | "ORDER" | "EMAIL" | "CARD" | "BANK";
export type ObservationSourceKind = SourceKind | "UNKNOWN";
export type UnmatchedObservationState = "UNMATCHED" | "CONFIRMED";
type ObservationFields = {
  documentId: string;
  sourceReference: string;
  sourceKind: ObservationSourceKind;
  merchant: string;
  occurredAt?: string | null;
  amountYen: number;
  orderId: string;
  transactionId: string;
};
export type UnmatchedObservation =
  | (ObservationFields & { __typename: "UnmatchedObservation" })
  | (ObservationFields & {
      __typename: "ConfirmedObservation";
      purchase: Pick<Purchase, "id" | "merchant" | "occurredAt">;
    });
type PurchaseCorrectionFields = {
  id: string;
  amountDeltaYen: number;
  reason: string;
  occurredAt: string;
  settlementMonth: string;
  paymentAllocations: PurchasePayment[];
};
export type PurchaseWideCorrection = PurchaseCorrectionFields & {
  __typename: "PurchaseWideCorrection";
};
export type PurchaseItemCorrection = PurchaseCorrectionFields & {
  __typename: "PurchaseItemCorrection";
  itemId: string;
};
export type PurchaseCorrection = PurchaseWideCorrection | PurchaseItemCorrection;
export type LoanBalance = {
  id: string;
  lenderMemberId: string;
  borrowerMemberId: string;
  principalYen: number;
  repaidYen: number;
  balanceYen: number;
};
export type Member = { id: string; displayName: string; role: "OWNER" | "MEMBER" };
export type Household = {
  id: string;
  name: string;
  revision: number;
  members: Member[];
  pools: Pool[];
  accounts: Account[];
  categories: Array<Category & { archived: boolean }>;
  defaultAllocation: Allocation[];
};
type SettlementLine = {
  memberId: string;
  memberName: string;
  scheduledYen: number;
  paidYen: number;
  carryYen: number;
  priorBalanceYen: number;
  monthlyAdjustmentYen: number;
  advanceCreditYen: number;
  amountDueYen: number;
};
type SettlementFields = {
  id: string;
  period: string;
  revision: number;
  lines: SettlementLine[];
};
export type OpenSettlement = SettlementFields & { __typename: "OpenSettlement" };
export type ClosedSettlement = SettlementFields & {
  __typename: "ClosedSettlement";
  createdAt: string;
};
export type Settlement = OpenSettlement | ClosedSettlement;
export type AllocationRule = {
  id: string;
  householdId: string;
  target: {
    __typename: "Category" | "ProductConcept" | "ProductVariant" | "MerchantAllocationRuleTarget";
    name: string;
  };
  revision: number;
  allocations: Allocation[];
};
export type ProductAlias = { id: string; alias: string; merchantKey: string; revision: number };
export type ProductVariant = {
  id: string;
  householdId: string;
  conceptId: string;
  name: string;
  normalizedName: string;
  brand?: string | null;
  packageSize?: string | null;
  barcode?: string | null;
  archived: boolean;
  revision: number;
  aliases: ProductAlias[];
};
export type ProductConcept = {
  id: string;
  householdId: string;
  name: string;
  normalizedName: string;
  categoryId?: string | null;
  archived: boolean;
  revision: number;
  variants: ProductVariant[];
};
type HouseholdInvitationFields = {
  id: string;
  householdId: string;
  expiresAt: string;
  createdAt: string;
};
export type HouseholdInvitation = HouseholdInvitationFields &
  (
    | { __typename: "PendingHouseholdInvitation" }
    | { __typename: "AcceptedHouseholdInvitation" }
    | { __typename: "RevokedHouseholdInvitation" }
    | { __typename: "ExpiredHouseholdInvitation" }
  );
export type LedgerEntryKind =
  | "FUNDING"
  | "PURCHASE"
  | "CORRECTION"
  | "ADVANCE"
  | "LOAN"
  | "REPAYMENT"
  | "GIFT"
  | "OTHER";

export type LedgerEntry = {
  id: string;
  kind: LedgerEntryKind;
  occurredAt: string;
  description: string;
  amountYen: number;
  currency: string;
  fromMemberId?: string | null;
  toMemberId?: string | null;
  poolId?: string | null;
  sourcePurchaseId?: string | null;
};
export type Connection<T> = {
  edges: Array<{ cursor: string; node: T }>;
  pageInfo: { endCursor?: string | null; hasNextPage: boolean };
  totalCount: number;
};

const apiErrorMessages: Record<string, string> = {
  BAD_USER_INPUT: "入力内容を確認してください",
  NOT_FOUND: "対象の記録が見つかりません。画面を更新してください",
  UNAUTHENTICATED: "ログインし直してから再送してください",
  FORBIDDEN: "操作する権限がありません。管理者に確認してください",
  CONFLICT: "記録が更新されました。最新の帳簿を確認してください",
  SERVER_ERROR: "一時的なサーバーエラーです。時間をおいて再送してください",
  INTERNAL: "一時的なサーバーエラーです。時間をおいて再送してください",
  INTERNAL_SERVER_ERROR: "一時的なサーバーエラーです。時間をおいて再送してください",
  SERVICE_UNAVAILABLE: "一時的なサーバーエラーです。時間をおいて再送してください",
  BAD_GATEWAY: "一時的なサーバーエラーです。時間をおいて再送してください",
  GATEWAY_TIMEOUT: "一時的なサーバーエラーです。時間をおいて再送してください",
};

export class ApiError extends Error {
  readonly code?: string;
  readonly status?: number;

  constructor(message: string, code?: string, status?: number) {
    const statusCode =
      code ??
      (status === 401
        ? "UNAUTHENTICATED"
        : status === 403
          ? "FORBIDDEN"
          : status === 404
            ? "NOT_FOUND"
            : status === 409
              ? "CONFLICT"
              : status !== undefined && status >= 500
                ? "SERVER_ERROR"
                : undefined);
    super((statusCode && apiErrorMessages[statusCode]) || message);
    this.code = statusCode;
    this.status = status;
  }
}

export class MutationUserError extends ApiError {
  constructor(message: string, code?: string, status?: number) {
    super(message, code, status);
    // 業務エラーの文言はサーバーが返した具体的な内容を優先し、コードごとの汎用文言で上書きしない。
    this.message = message;
  }
}

type GraphQLIssue = { message: string; extensions?: Record<string, unknown> };
type GraphQLPayload = { data?: Record<string, unknown> | null; errors?: GraphQLIssue[] };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readGraphQLIssue(value: unknown): GraphQLIssue | null {
  if (!isRecord(value) || typeof value.message !== "string") return null;
  const extensions = value.extensions;
  if (extensions !== undefined && !isRecord(extensions)) return null;
  return { message: value.message, extensions };
}

/** JSONレスポンスをGraphQLのペイロードとして検証する。検証できない場合はnull。 */
function readGraphQLPayload(value: unknown): GraphQLPayload | null {
  if (!isRecord(value)) return null;
  const data = value.data;
  if (data !== undefined && data !== null && !isRecord(data)) return null;
  const rawErrors = value.errors;
  if (rawErrors === undefined) return { data };
  if (!Array.isArray(rawErrors)) return null;
  const errors: GraphQLIssue[] = [];
  for (const rawError of rawErrors) {
    const issue = readGraphQLIssue(rawError);
    if (!issue) return null;
    errors.push(issue);
  }
  return { data, errors };
}

function toGraphQLResponse(payload: GraphQLPayload): GraphQLResponse | null {
  const { data, errors } = payload;
  if (data !== undefined && data !== null) {
    return errors?.length ? { data, errors } : { data };
  }
  return errors?.length ? { errors } : null;
}

function issueCode(issue: GraphQLIssue): string | undefined {
  const code = issue.extensions?.code;
  return typeof code === "string" ? code : undefined;
}

/**
 * 購読ストリームは一時的なサーバー障害だけ再試行する。
 * 認証・入力エラーは再試行しても回復せず、無限に接続を繰り返すだけになる。
 */
function isRetryableSubscriptionError(error: ApiError) {
  return (
    error.status === 429 ||
    (error.status !== undefined && error.status >= 500) ||
    [
      "SERVER_ERROR",
      "INTERNAL",
      "INTERNAL_SERVER_ERROR",
      "SERVICE_UNAVAILABLE",
      "BAD_GATEWAY",
      "GATEWAY_TIMEOUT",
    ].includes(error.code ?? "")
  );
}

function sleepWithSignal(ms: number, signal: AbortSignal): Promise<void> {
  if (signal.aborted) return Promise.resolve();
  return new Promise((resolve) => {
    const onAbort = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", onAbort);
      resolve();
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    signal.addEventListener("abort", onAbort, { once: true });
  });
}

let browserEnvironment: Environment | undefined;

export function createRelayEnvironment(): Environment {
  const network = Network.create(
    async (operation, variables) => {
      const response = await fetch("/graphql", {
        method: "POST",
        credentials: "include",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ query: operation.text, variables }),
      });
      if (!response.ok)
        throw new ApiError(`GraphQL API returned ${response.status}`, undefined, response.status);
      const payload = readGraphQLPayload(await response.json());
      if (!payload) throw new ApiError("GraphQL API returned an invalid response");
      const issue = payload.errors?.[0];
      if (issue) throw new ApiError(issue.message, issueCode(issue));
      const graphQLResponse = toGraphQLResponse(payload);
      if (!graphQLResponse) throw new ApiError("GraphQL API returned an invalid response");
      return graphQLResponse;
    },
    (operation, variables) =>
      Observable.create<GraphQLResponse>((sink) => {
        const controller = new AbortController();
        // abortはawaitの合間に他から走るため、narrowingを避ける関数経由で都度読む
        const isAborted = () => controller.signal.aborted;
        let after = typeof variables.after === "string" ? variables.after : undefined;

        const run = async () => {
          let retryDelay = 1000;
          for (;;) {
            if (controller.signal.aborted) return;
            try {
              const response = await fetch("/graphql", {
                method: "POST",
                credentials: "include",
                headers: {
                  accept: "text/event-stream",
                  "content-type": "application/json",
                },
                body: JSON.stringify({
                  query: operation.text,
                  variables: after === undefined ? variables : { ...variables, after },
                }),
                signal: controller.signal,
              });
              if (!response.ok)
                throw new ApiError(
                  `GraphQL API returned ${response.status}`,
                  undefined,
                  response.status,
                );
              if (!response.body) throw new ApiError("GraphQL subscription stream is unavailable");

              const reader = response.body.getReader();
              const decoder = new TextDecoder();
              let buffer = "";
              let completed = false;
              const drainBuffer = () => {
                for (;;) {
                  const boundary = /\r?\n\r?\n/.exec(buffer);
                  if (!boundary) break;
                  const frame = buffer.slice(0, boundary.index).replace(/\r\n/g, "\n");
                  buffer = buffer.slice(boundary.index + boundary[0].length);
                  let eventName = "message";
                  const data: string[] = [];
                  for (const line of frame.split("\n")) {
                    if (line.startsWith("event:")) eventName = line.slice(6).trim();
                    if (line.startsWith("data:")) data.push(line.slice(5).trimStart());
                  }
                  if (eventName === "complete") {
                    completed = true;
                    break;
                  }
                  if (eventName !== "next" || data.length === 0) continue;
                  let parsed: unknown;
                  try {
                    parsed = JSON.parse(data.join("\n"));
                  } catch {
                    continue;
                  }
                  const payload = readGraphQLPayload(parsed);
                  if (!payload) continue;
                  const issue = payload.errors?.[0];
                  if (issue) throw new ApiError(issue.message, issueCode(issue));
                  const firstEntry = payload.data ? Object.values(payload.data)[0] : undefined;
                  if (isRecord(firstEntry) && typeof firstEntry.cursor === "string") {
                    after = firstEntry.cursor;
                  }
                  const frameResponse = toGraphQLResponse(payload);
                  if (!frameResponse) continue;
                  sink.next(frameResponse);
                  retryDelay = 1000;
                }
              };
              for (;;) {
                if (isAborted()) break;
                const { done, value } = await reader.read();
                if (done) {
                  buffer += decoder.decode();
                  drainBuffer();
                  break;
                }
                buffer += decoder.decode(value, { stream: true });
                drainBuffer();
                if (completed) break;
              }
              await reader.cancel().catch(() => undefined);
              if (isAborted()) return;
              if (completed) {
                sink.complete();
                return;
              }
            } catch (error) {
              if (isAborted()) return;
              if (error instanceof ApiError && !isRetryableSubscriptionError(error)) {
                sink.error(error);
                return;
              }
            }

            await sleepWithSignal(retryDelay, controller.signal);
            retryDelay = Math.min(retryDelay * 2, 10_000);
          }
        };

        void run();
        return () => {
          controller.abort();
        };
      }),
  );
  return new Environment({ network, store: new Store(new RecordSource()) });
}

export function getRelayEnvironment() {
  if (typeof window === "undefined") return createRelayEnvironment();
  if (!browserEnvironment) browserEnvironment = createRelayEnvironment();
  return browserEnvironment;
}

export function useTypedGraphqlMutation<TOperation extends MutationParameters, TResult>(
  operation: GraphQLTaggedNode,
  readResult: (response: TOperation["response"]) => TResult,
) {
  const relayEnvironment = useRelayEnvironment();
  const readResultRef = useRef(readResult);
  useEffect(() => {
    readResultRef.current = readResult;
  }, [readResult]);
  const inFlightRef = useRef(0);
  const [inFlightCount, setInFlightCount] = useState(0);
  const mutate = useCallback(
    (variables: TOperation["variables"]) =>
      new Promise<TResult>((resolve, reject) => {
        inFlightRef.current += 1;
        setInFlightCount(inFlightRef.current);
        let finished = false;
        const finish = () => {
          if (finished) return;
          finished = true;
          inFlightRef.current -= 1;
          setInFlightCount(inFlightRef.current);
        };
        try {
          commitMutation<TOperation>(relayEnvironment, {
            mutation: operation,
            variables,
            onCompleted: (response, errors) => {
              finish();
              if (errors?.length) {
                reject(new ApiError(errors[0]?.message ?? "GraphQLエラーが発生しました"));
                return;
              }
              try {
                resolve(readResultRef.current(response));
              } catch (reason) {
                reject(reason);
              }
            },
            onError: (reason) => {
              finish();
              reject(reason);
            },
          });
        } catch (reason) {
          finish();
          reject(reason);
        }
      }),
    [operation, relayEnvironment],
  );
  // 呼び出し側が依存配列に使えるよう、戻り値のオブジェクトも安定させる
  return useMemo(() => ({ mutate, isInFlight: inFlightCount > 0 }), [mutate, inFlightCount]);
}

export async function getViewer(): Promise<{ id: string; displayName: string; email?: string }> {
  const response = await fetch("/auth/me", { credentials: "include" });
  if (!response.ok)
    throw new ApiError(`Session API returned ${response.status}`, undefined, response.status);
  const data: unknown = await response.json();
  if (isRecord(data) && data.authenticated === false)
    throw new ApiError("ログインが必要です", "UNAUTHENTICATED", 401);
  const viewer = isRecord(data) ? data.viewer : undefined;
  if (!isRecord(viewer) || typeof viewer.id !== "string")
    throw new ApiError("ログイン情報を取得できませんでした");
  return {
    id: viewer.id,
    displayName: typeof viewer.displayName === "string" ? viewer.displayName : "メンバー",
    email: typeof viewer.email === "string" ? viewer.email : undefined,
  };
}

export function makeIdempotencyKey() {
  return crypto.randomUUID();
}
