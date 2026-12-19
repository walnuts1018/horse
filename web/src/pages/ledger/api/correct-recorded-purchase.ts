import { graphql } from "react-relay";

import {
  commitGraphQLMutation,
  MutationUserError,
  type CorrectRecordedPurchaseMutation,
} from "../../../shared/api";

const correctRecordedPurchaseMutation = graphql`
  mutation CorrectRecordedPurchaseMutation($input: CorrectRecordedPurchaseInput!) {
    correctRecordedPurchase(input: $input) {
      __typename
      ... on CreatePurchaseSuccess {
        result {
          id
          revision
        }
      }
      ... on CreatePurchaseUserError {
        code
        message
      }
    }
  }
`;

export type CorrectRecordedPurchaseInput = CorrectRecordedPurchaseMutation["variables"]["input"];

export function correctRecordedPurchase(input: CorrectRecordedPurchaseInput) {
  return commitGraphQLMutation<CorrectRecordedPurchaseMutation, void>(
    correctRecordedPurchaseMutation,
    { input },
    ({ correctRecordedPurchase: result }) => {
      if (result.__typename === "CreatePurchaseUserError") {
        throw new MutationUserError(result.message, result.code);
      }
      if (
        result.__typename !== "CreatePurchaseSuccess" ||
        result.result.id !== input.purchaseId ||
        result.result.revision <= input.expectedRevision
      ) {
        throw new Error("訂正結果を取得できませんでした。");
      }
    },
  );
}
