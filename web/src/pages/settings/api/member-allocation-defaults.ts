import { graphql } from "react-relay";

import {
  commitGraphQLMutation,
  assertGraphQLMutationSuccess,
  type SetMemberAllocationDefaultsMutation,
} from "../../../shared/api";

const setMemberAllocationDefaultsMutation = graphql`
  mutation SetMemberAllocationDefaultsMutation($input: SetMemberAllocationDefaultsInput!) {
    setMemberAllocationDefaults(input: $input) {
      __typename
      ... on SetMemberAllocationDefaultsSuccess {
        effectiveFrom
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export function setMemberAllocationDefaults(
  input: SetMemberAllocationDefaultsMutation["variables"]["input"],
) {
  return commitGraphQLMutation<SetMemberAllocationDefaultsMutation, void>(
    setMemberAllocationDefaultsMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.setMemberAllocationDefaults,
        "SetMemberAllocationDefaultsSuccess",
        "負担割合を保存できませんでした",
        "負担割合の保存結果を取得できませんでした",
      );
    },
  );
}
