import { graphql } from "react-relay";

import type { ReviewBatchMutation, ReviewBatchMutation$variables } from "../../../shared/api";

import { commitGraphQLMutation, MutationUserError } from "../../../shared/api";

const mutation = graphql`
  mutation ReviewBatchMutation($input: BatchReviewInput!) {
    confirmPurchaseBatch(input: $input) {
      __typename
      ... on BatchReviewSuccess {
        count
        totalYen
        sharedBeforeYen
        sharedAfterYen
        lines {
          memberId
          beforeYen
          afterYen
        }
      }
      ... on ReviewPurchaseUserError {
        code
        message
      }
    }
  }
`;

export type BatchInput = ReviewBatchMutation$variables["input"];
type Response = ReviewBatchMutation["response"]["confirmPurchaseBatch"];
type BatchImpact = Extract<Response, { readonly __typename: "BatchReviewSuccess" }>;

export function confirmPurchaseBatch(input: BatchInput) {
  return commitGraphQLMutation<ReviewBatchMutation, Omit<BatchImpact, "__typename">>(
    mutation,
    { input },
    ({ confirmPurchaseBatch: result }) => {
      if (result.__typename === "ReviewPurchaseUserError")
        throw new MutationUserError(result.message, result.code);
      if (result.__typename !== "BatchReviewSuccess")
        throw new Error("一括確定の結果を取得できませんでした。");
      const { count, totalYen, sharedBeforeYen, sharedAfterYen, lines } = result;
      return {
        count,
        totalYen,
        sharedBeforeYen,
        sharedAfterYen,
        lines: lines.map(({ memberId, beforeYen, afterYen }) => ({
          memberId,
          beforeYen,
          afterYen,
        })),
      };
    },
  );
}
