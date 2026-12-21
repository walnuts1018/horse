import type { PurchaseHistoryQuery$data } from "../../src/shared/api/__generated__/PurchaseHistoryQuery.graphql";

import { japanMonth } from "../../src/shared/lib";
import { isRecord } from "../../src/shared/lib/guard";
import {
  storyBankId,
  storyCardId,
  storyDailyCategoryId,
  storyFoodCategoryId,
  storyHousehold,
  storyOtherMemberId,
  storySharedPoolId,
  storyViewerId,
} from "./fixtures";

type PurchaseNode = PurchaseHistoryQuery$data["purchases"]["edges"][number]["node"];

export const pageConnection = <T>(nodes: readonly T[]) => ({
  edges: nodes.map((node, index) => ({ cursor: String(index), node })),
  pageInfo: {
    endCursor: nodes.length ? String(nodes.length - 1) : null,
    hasNextPage: false,
    hasPreviousPage: false,
    startCursor: nodes.length ? "0" : null,
  },
  totalCount: nodes.length,
});

const purchase = (
  id: string,
  day: number,
  merchant: string,
  itemName: string,
  amountYen: number,
  categoryId: string,
  needsReview = false,
) => {
  const occurredAt = `${japanMonth(new Date())}-${String(day).padStart(2, "0")}T15:00:00+09:00`;
  return {
    __typename: "Purchase",
    id,
    householdId: storyHousehold.id,
    occurredAt,
    datePrecision: "DATE_TIME",
    merchant,
    origin: needsReview ? "AI" : "MANUAL",
    hasEvidence: needsReview,
    sourceKinds: needsReview ? ["RECEIPT"] : [],
    payer: null,
    paymentAllocations: [
      {
        paymentAccountId: storyCardId,
        amountYen,
        account: { id: storyCardId, name: "家族カード" },
      },
    ],
    items: [
      {
        id: `${id}-item`,
        name: itemName,
        amountYen,
        remainingRefundableAmountYen: amountYen,
        currency: "JPY",
        quantity: null,
        printedUnitPrice: null,
        effectiveUnitPrice: null,
        revision: 1,
        categoryId,
        productVariantId: null,
        allocations: [{ poolId: storySharedPoolId, poolName: "生活費", weight: 100, amountYen }],
        memberAllocations: [],
        tags: [],
      },
    ],
    totalYen: amountYen,
    correctionAmountYen: 0,
    correctionCount: 0,
    recordedAdjustments: [],
    effectiveSettlement: null,
    remainingRefundableAmountYen: amountYen,
    revision: 1,
    status: "POSTED",
    reviewStatus: needsReview ? "PENDING" : "CONFIRMED",
    createdAt: occurredAt,
    updatedAt: occurredAt,
  } satisfies PurchaseNode & { __typename: "Purchase" };
};

const recentPurchases = () => [
  purchase("story-purchase-b", 6, "駅前スーパー", "牛乳", 228, storyFoodCategoryId, true),
  purchase("story-purchase-a", 2, "ドラッグストア", "食器用洗剤", 438, storyDailyCategoryId),
];

const purchases = ({ filter, itemMode }: Record<string, unknown>) => {
  const conditions = (filter ?? {}) as {
    householdId?: string;
    search?: string;
    reviewStatus?: string;
    categoryId?: string;
  };
  const matches = recentPurchases()
    .filter(
      (entry) =>
        (!conditions.search ||
          entry.merchant.includes(conditions.search) ||
          entry.items.some((item) => item.name.includes(conditions.search ?? ""))) &&
        (!conditions.reviewStatus || entry.reviewStatus === conditions.reviewStatus) &&
        (!conditions.categoryId ||
          entry.items.some((item) => item.categoryId === conditions.categoryId)),
    )
    .map((entry) =>
      Object.assign(entry, { householdId: conditions.householdId ?? storyHousehold.id }),
    );
  const connection = pageConnection(matches);
  return {
    purchases: {
      ...connection,
      ...(itemMode === true && {
        totalItemCount: matches.reduce((count, entry) => count + entry.items.length, 0),
        edges: connection.edges.map((edge) => ({ ...edge, matchingItems: edge.node.items })),
      }),
      syncCursor: "story-cursor",
    },
  };
};

const storyLines = [
  { memberId: storyViewerId, memberName: "花子", due: 28000, prior: -2300 },
  { memberId: storyOtherMemberId, memberName: "太郎", due: 33700, prior: 3400 },
];

const storyLoan = {
  id: "story-loan",
  lenderMemberId: storyViewerId,
  borrowerMemberId: storyOtherMemberId,
  principalYen: 3000,
  repaidYen: 1000,
  balanceYen: 2000,
};

const ledger = () => ({
  ledger: pageConnection([
    {
      __typename: "FundingLedgerEntry",
      __isLedgerEntry: "FundingLedgerEntry",
      id: "story-funding",
      occurredAt: `${japanMonth(new Date())}-05T10:00:00+09:00`,
      createdAt: `${japanMonth(new Date())}-05T10:00:00+09:00`,
      description: "生活費",
      amountYen: 15000,
      currency: "JPY",
      member: { id: storyViewerId, displayName: "花子" },
      pool: { __typename: "SharedPool", id: storySharedPoolId, name: "生活費" },
    },
  ]),
});

export const householdGraphql = {
  HomeDashboardQuery: (variables: Record<string, unknown>) => ({
    pendingPurchases: {
      totalCount: recentPurchases().filter(({ reviewStatus }) => reviewStatus === "PENDING").length,
    },
    monthlyCategorySpending: [{ period: variables.period, amountYen: 17340 }],
    settlement: {
      __typename: "OpenSettlement",
      lines: storyLines.map(({ due }) => ({ amountDueYen: due })),
    },
  }),
  AccountBalancesQuery: () => ({
    accountBalances: [{ accountId: storyBankId, balanceYen: 62430, currency: "JPY" }],
  }),
  PurchasesQuery: purchases,
  PurchaseHistoryQuery: purchases,
  PurchaseCorrectionsPaginationQuery: () => ({ purchaseCorrections: pageConnection([]) }),
  ProductCatalogQuery: () => ({ productCatalog: pageConnection([]) }),
  PurchaseDefaultsQuery: () => ({ purchaseDefaults: [] }),
  PurchaseAllocationRulesQuery: () => ({ allocationRules: pageConnection([]) }),
  ProductSuggestionsQuery: () => ({ productSuggestions: [] }),
  TagsQuery: () => ({ tags: pageConnection([]) }),
  UnmatchedObservationsQuery: () => ({ unmatchedObservations: pageConnection([]) }),
  HouseholdLedgerQuery: ledger,
  HouseholdLedgerPaginationQuery: ledger,
  LoanBalancesQuery: () => ({ loanBalances: pageConnection([storyLoan]) }),
  SettlementActivityQuery: ({
    after,
    kinds,
    filter,
    includeCancelled,
  }: Record<string, unknown>) => {
    const criteria = isRecord(filter) ? filter : {};
    const fromMember = { fromMemberName: "太郎", toMemberName: null, toMemberId: null };
    const settlement = {
      id: "activity-settlement",
      recordId: "00000000-0000-0000-0000-000000000051",
      revision: 1,
      editable: true,
      fromMemberId: storyHousehold.members[0]?.id ?? "",
      toMemberId: storyHousehold.members[1]?.id ?? "",
      kind: "SETTLEMENT_TRANSFER",
      state: "ACTIVE",
      amountYen: 600,
      occurredAt: "2026-12-18T03:00:00Z",
      fromMemberName: "太郎",
      toMemberName: "花子",
      description: null,
      affectsSettlement: true,
    };
    const records = [
      settlement,
      {
        ...settlement,
        ...fromMember,
        id: "activity-shared",
        recordId: "00000000-0000-0000-0000-000000000052",
        kind: "SHARED_DEPOSIT",
        amountYen: 2100,
        occurredAt: "2026-11-30T15:00:00Z",
        description: "共用口座",
      },
      {
        ...settlement,
        id: "activity-cancelled",
        editable: false,
        kind: "GIFT",
        state: "CANCELLED",
        amountYen: 400,
        occurredAt: "2026-11-30T14:59:00Z",
        affectsSettlement: false,
      },
      {
        ...settlement,
        ...fromMember,
        id: "activity-cancelled-deposit",
        editable: false,
        kind: "SHARED_DEPOSIT",
        state: "CANCELLED",
        amountYen: 900,
        occurredAt: "2026-10-14T01:00:00Z",
        affectsSettlement: false,
      },
      {
        ...settlement,
        id: "activity-loan",
        editable: false,
        kind: "LOAN",
        amountYen: 2000,
        occurredAt: "2026-10-01T01:00:00Z",
        affectsSettlement: false,
      },
    ].filter((record) => {
      const when = Date.parse(record.occurredAt);
      return (
        (!Array.isArray(kinds) || kinds.includes(record.kind)) &&
        (includeCancelled !== false || record.state !== "CANCELLED") &&
        (!criteria.state || criteria.state === record.state) &&
        (!criteria.fromMemberId || criteria.fromMemberId === record.fromMemberId) &&
        (!criteria.toMemberId || criteria.toMemberId === record.toMemberId) &&
        (!criteria.amountYen || criteria.amountYen === record.amountYen) &&
        (typeof criteria.from !== "string" || when >= Date.parse(criteria.from)) &&
        (typeof criteria.before !== "string" || when < Date.parse(criteria.before))
      );
    });
    const start = records.findIndex(({ id }) => id === after) + 1;
    const limit = criteria.state === "CANCELLED" ? 1 : 2;
    const current = records.slice(start, start + limit);
    return {
      settlementActivity: {
        edges: current.map((node) => ({ node, cursor: node.id })),
        pageInfo: {
          endCursor: current.at(-1)?.id ?? null,
          hasNextPage: start + limit < records.length,
        },
      },
    };
  },
  SettlementQuery: (variables: Record<string, unknown>) => {
    const period = String(variables.period);
    const lines = storyLines.map(({ memberId, memberName, due, prior }) => ({
      memberId,
      memberName,
      scheduledYen: 45300,
      paidYen: 15000,
      carryYen: prior,
      priorBalanceYen: prior,
      monthlyAdjustmentYen: 0,
      advanceCreditYen: 0,
      amountDueYen: due,
      evidence: [],
    }));
    return {
      settlement: {
        __typename: "OpenSettlement",
        period,
        id: `${String(variables.householdId)}-${period}`,
        revision: 1,
        lines,
        actuals: {
          members: lines.map(({ memberId, memberName }, index) => ({
            memberId,
            memberName,
            personalPaymentsYen: index === 0 ? 1500 : 900,
            sharedDepositsYen: index === 0 ? 300 : 700,
            costShareYen: index === 0 ? 1300 : 2100,
            settledYen: 0,
            priorNetYen: 0,
            netYen: index === 0 ? 500 : -500,
          })),
          sharedDepositsYen: 1000,
          sharedExpensesYen: 1000,
          sharedCarryYen: 0,
          unknownPayerYen: 0,
        },
        pendingPreview: {
          differences: [{ memberId: storyViewerId, amountDueDifferenceYen: 228 }],
          lines: lines.map(({ memberId, memberName, amountDueYen }) => ({
            memberId,
            memberName,
            amountDueYen: amountDueYen + (memberId === storyViewerId ? 228 : 0),
          })),
        },
      },
    };
  },
};
