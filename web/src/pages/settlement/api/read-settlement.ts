import { fetchQuery } from "react-relay";

import { loanBalancesQuery } from "../../../entities/ledger";
import {
  getRelayEnvironment,
  type LoanBalance,
  type LoanBalancesQuery,
  type LoanBalancesQuery$data,
  type ClosedSettlement,
  type OpenSettlement,
  type Settlement,
  type SettlementQuery,
  type SettlementQuery$data,
} from "../../../shared/api";
import { settlementQuery } from "./settlement-operations";

type SettlementRecord = SettlementQuery$data["settlement"];
type LoanBalanceRecord = LoanBalancesQuery$data["loanBalances"]["edges"][number]["node"];

export type SettlementEvidence = {
  kind: string;
  label: string;
  amountYen: number;
  sourceId: string;
  purchaseId: string | null;
  occurredAt: string | null;
};

type SettlementLineWithEvidence = Settlement["lines"][number] & { evidence: SettlementEvidence[] };
type PendingSettlementPreview = {
  lines: { memberId: string; memberName: string; amountDueYen: number }[];
  differences: { memberId: string; amountDueDifferenceYen: number }[];
};

export type SettlementWithEvidence = { actuals: SettlementRecord["actuals"] } & (
  | (Omit<OpenSettlement, "lines"> & {
      lines: SettlementLineWithEvidence[];
      pendingPreview: PendingSettlementPreview;
    })
  | (Omit<ClosedSettlement, "lines"> & { lines: SettlementLineWithEvidence[] })
);

export type LoanBalancePage = {
  loans: LoanBalance[];
  endCursor: string | null;
  hasNextPage: boolean;
};

export async function readSettlement(
  householdId: string,
  period: string,
): Promise<SettlementWithEvidence> {
  const data = await fetchQuery<SettlementQuery>(
    getRelayEnvironment(),
    settlementQuery,
    { householdId, period },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!data) throw new Error("精算情報を取得できませんでした");
  return mapSettlement(data.settlement);
}

export async function readLoanBalances(
  householdId: string,
  { after, first = 50 }: { after?: string | null; first?: number } = {},
): Promise<LoanBalancePage> {
  const data: LoanBalancesQuery$data | undefined = await fetchQuery<LoanBalancesQuery>(
    getRelayEnvironment(),
    loanBalancesQuery,
    { householdId, after, first },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!data) throw new Error("貸付残高を取得できませんでした");
  return {
    loans: data.loanBalances.edges.map(({ node }) => mapLoanBalance(node)),
    endCursor: data.loanBalances.pageInfo.endCursor ?? null,
    hasNextPage: data.loanBalances.pageInfo.hasNextPage,
  };
}

function mapSettlement(record: SettlementRecord): SettlementWithEvidence {
  const fields = {
    id: record.id,
    period: record.period,
    revision: record.revision,
    actuals: record.actuals,
    lines: record.lines.map((line) => ({
      memberId: line.memberId,
      memberName: line.memberName,
      scheduledYen: line.scheduledYen,
      paidYen: line.paidYen,
      carryYen: line.carryYen,
      priorBalanceYen: line.priorBalanceYen,
      monthlyAdjustmentYen: line.monthlyAdjustmentYen,
      advanceCreditYen: line.advanceCreditYen,
      amountDueYen: line.amountDueYen,
      evidence: line.evidence.map((item) => ({
        kind: item.kind,
        label: item.label,
        amountYen: item.amountYen,
        sourceId: item.sourceId,
        purchaseId: item.purchaseId ?? null,
        occurredAt: item.occurredAt ?? null,
      })),
    })),
  };
  switch (record.__typename) {
    case "OpenSettlement":
      if (!record.pendingPreview) throw new Error("精算の参考額を取得できませんでした");
      return {
        ...fields,
        __typename: "OpenSettlement",
        pendingPreview: {
          lines: record.pendingPreview.lines.map((line) => ({
            memberId: line.memberId,
            memberName: line.memberName,
            amountDueYen: line.amountDueYen,
          })),
          differences: record.pendingPreview.differences.map((line) => ({
            memberId: line.memberId,
            amountDueDifferenceYen: line.amountDueDifferenceYen,
          })),
        },
      };
    case "ClosedSettlement":
      if (!record.createdAt) throw new Error("精算情報の確定日時を取得できませんでした");
      return { ...fields, __typename: "ClosedSettlement", createdAt: record.createdAt };
    default:
      throw new Error(`未対応の精算型です: ${record.__typename}`);
  }
}

function mapLoanBalance(record: LoanBalanceRecord): LoanBalance {
  return {
    id: record.id,
    lenderMemberId: record.lenderMemberId,
    borrowerMemberId: record.borrowerMemberId,
    principalYen: record.principalYen,
    repaidYen: record.repaidYen,
    balanceYen: record.balanceYen,
  };
}
