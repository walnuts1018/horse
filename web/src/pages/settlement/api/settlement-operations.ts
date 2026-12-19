import { graphql } from "react-relay";

export const settlementQuery = graphql`
  query SettlementQuery($householdId: ID!, $period: YearMonth!) {
    settlement(householdId: $householdId, period: $period) {
      __typename
      id
      period
      revision
      actuals {
        members {
          memberId
          memberName
          personalPaymentsYen
          sharedDepositsYen
          costShareYen
          settledYen
          priorNetYen
          netYen
        }
        sharedDepositsYen
        sharedExpensesYen
        sharedCarryYen
        unknownPayerYen
      }
      lines {
        memberId
        memberName
        scheduledYen
        paidYen
        carryYen
        priorBalanceYen
        monthlyAdjustmentYen
        advanceCreditYen
        amountDueYen
        evidence {
          kind
          label
          amountYen
          sourceId
          purchaseId
          occurredAt
        }
      }
      ... on OpenSettlement {
        pendingPreview {
          lines {
            memberId
            memberName
            amountDueYen
          }
          differences {
            memberId
            amountDueDifferenceYen
          }
        }
      }
      ... on ClosedSettlement {
        createdAt
      }
    }
  }
`;
