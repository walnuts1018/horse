import { graphql, useLazyLoadQuery } from "react-relay";

import type { SpendingAnalysisQuery, SpendingAnalysisQuery$variables } from "../../../shared/api";

const spendingAnalysisQuery = graphql`
  query SpendingAnalysisQuery(
    $householdId: ID!
    $from: YearMonth!
    $to: YearMonth!
    $includePending: Boolean!
  ) {
    monthlyCategorySpending(
      householdId: $householdId
      from: $from
      to: $to
      includePending: $includePending
    ) {
      period
      categoryId
      categoryName
      amountYen
      expenseYen
      refundYen
    }
    monthlySpendingCoverage(householdId: $householdId, from: $from, to: $to)
      @include(if: $includePending) {
      period
      pendingWithoutItemsCount
    }
  }
`;

export function useSpendingAnalysis(variables: SpendingAnalysisQuery$variables) {
  return useLazyLoadQuery<SpendingAnalysisQuery>(spendingAnalysisQuery, variables, {
    fetchPolicy: "store-and-network",
  });
}
