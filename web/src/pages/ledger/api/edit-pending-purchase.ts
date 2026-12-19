import { graphql } from "react-relay";

import {
  commitGraphQLMutation,
  MutationUserError,
  type EditPendingPurchaseMutation,
} from "../../../shared/api";

const editPendingPurchaseMutation = graphql`
  mutation EditPendingPurchaseMutation($input: EditPendingPurchaseInput!) {
    editPendingPurchase(input: $input) {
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

export type EditPendingPurchaseInput = EditPendingPurchaseMutation["variables"]["input"];

export function editPendingPurchase(input: EditPendingPurchaseInput) {
  return commitGraphQLMutation<EditPendingPurchaseMutation, void>(
    editPendingPurchaseMutation,
    { input },
    ({ editPendingPurchase: result }) => {
      if (result.__typename === "CreatePurchaseUserError") {
        throw new MutationUserError(result.message, result.code);
      }
      if (
        result.__typename !== "CreatePurchaseSuccess" ||
        result.result.id !== input.purchaseId ||
        result.result.revision <= input.expectedRevision
      ) {
        throw new Error("会計の更新結果を取得できませんでした。");
      }
    },
  );
}
