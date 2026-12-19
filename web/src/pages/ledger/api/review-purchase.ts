import { graphql } from "react-relay";

import {
  commitGraphQLMutation,
  MutationUserError,
  type ReviewPurchaseMutation,
} from "../../../shared/api";

const reviewPurchaseMutation = graphql`
  mutation ReviewPurchaseMutation($input: ReviewPurchaseInput!) {
    reviewPurchase(input: $input) {
      __typename
      ... on ReviewPurchaseSuccess {
        purchaseId
        revision
        reviewStatus
      }
      ... on ReviewPurchaseUserError {
        code
        message
      }
    }
  }
`;

export type ReviewPurchaseCommand = ReviewPurchaseMutation["variables"]["input"];

export function reviewPurchase(input: ReviewPurchaseCommand) {
  return commitGraphQLMutation<ReviewPurchaseMutation, void>(
    reviewPurchaseMutation,
    { input },
    ({ reviewPurchase: result }) => {
      if (result.__typename === "ReviewPurchaseUserError") {
        throw new MutationUserError(result.message, result.code);
      }
      const expectedStatus = {
        CONFIRM: "CONFIRMED",
        REJECT: "REJECTED",
        DELETE: "DELETED",
        REOPEN: "PENDING",
      };
      const status =
        input.decision === "%future added value" ? null : expectedStatus[input.decision];
      if (
        result.__typename !== "ReviewPurchaseSuccess" ||
        result.purchaseId !== input.purchaseId ||
        result.revision !== input.expectedRevision + 1 ||
        result.reviewStatus !== status
      ) {
        throw new Error("会計の確認結果を取得できませんでした。");
      }
    },
  );
}
