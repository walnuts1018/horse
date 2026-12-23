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
export type Category = { id: string; name: string; archived?: boolean };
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
export type PurchaseReviewStatus = "PENDING" | "CONFIRMED" | "REJECTED" | "DELETED";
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
  effectiveSettlement?: {
    payer: LedgerPurchasePayer;
    totalYen: number;
    memberAmounts: ReadonlyArray<{ memberId: string; amountYen: number }>;
  } | null;
  recordedAdjustments?: readonly {
    id: string;
    cancelledItemId?: string | null;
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
  occurredAt: string | null;
  occurredOn: string | null;
  reportedAmountYen: number | null;
  orderId: string;
  transactionId: string;
};
export type UnmatchedObservation =
  | (ObservationFields & { __typename: "UnmatchedObservation"; ignored: boolean })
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
export type Member = {
  id: string;
  displayName: string;
  loginLinked?: boolean | null;
  role: "OWNER" | "MEMBER";
};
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
