import { fetchQuery } from "react-relay";

import {
  getRelayEnvironment,
  commitGraphQLMutationResult,
  type MatchRecurringExpenseMutation,
  type RecurringExpenseMatchCandidatesQuery,
  type RecurringExpenseMatchCandidatesQuery$data,
} from "../../../shared/api";
import { recurringExpenseMatchCandidatesQuery } from "./operations";
import { matchRecurringExpenseMutation } from "./recurring-expense-operations";

export type RecurringExpenseMatchCandidate =
  RecurringExpenseMatchCandidatesQuery$data["purchases"]["edges"][number]["node"];

export type RecurringExpenseMatchCandidatesPage = {
  candidates: RecurringExpenseMatchCandidate[];
  hasNextPage: boolean;
  endCursor: string | null;
};

export async function readRecurringExpenseMatchCandidates(
  householdId: string,
  search: string,
  after: string | null = null,
  first = 30,
): Promise<RecurringExpenseMatchCandidatesPage> {
  const trimmedSearch = search.trim();
  const result: RecurringExpenseMatchCandidatesQuery$data | undefined =
    await fetchQuery<RecurringExpenseMatchCandidatesQuery>(
      getRelayEnvironment(),
      recurringExpenseMatchCandidatesQuery,
      {
        filter: { householdId, ...(trimmedSearch ? { search: trimmedSearch } : {}) },
        after,
        first,
      },
      { fetchPolicy: "network-only" },
    ).toPromise();
  if (!result) throw new Error("購入履歴を取得できませんでした");
  return {
    candidates: result.purchases.edges.map(({ node }) => node),
    hasNextPage: result.purchases.pageInfo.hasNextPage,
    endCursor: result.purchases.pageInfo.endCursor ?? null,
  };
}

export function matchRecurringExpense(input: MatchRecurringExpenseMutation["variables"]["input"]) {
  return commitGraphQLMutationResult<
    MatchRecurringExpenseMutation,
    NonNullable<MatchRecurringExpenseMutation["response"]["matchRecurringExpense"]["result"]>
  >(
    matchRecurringExpenseMutation,
    { input },
    (response) => response.matchRecurringExpense,
    "MatchRecurringExpenseSuccess",
    "定期支出の実績を照合できませんでした",
  );
}
