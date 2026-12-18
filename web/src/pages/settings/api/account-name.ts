import { graphql } from "react-relay";

import type { RenameAccountMutation } from "../../../shared/api";

import { commitGraphQLMutationResult } from "../../../shared/api";

const renameAccountMutation = graphql`
  mutation RenameAccountMutation($input: RenameAccountInput!) {
    renameAccount(input: $input) {
      __typename
      ... on RenameAccountSuccess {
        result {
          id
          name
        }
      }
      ... on RenameAccountUserError {
        message
      }
    }
  }
`;

export function renameAccount(input: RenameAccountMutation["variables"]["input"]) {
  return commitGraphQLMutationResult<
    RenameAccountMutation,
    Extract<
      RenameAccountMutation["response"]["renameAccount"],
      { __typename: "RenameAccountSuccess" }
    >["result"]
  >(
    renameAccountMutation,
    { input },
    (response) => response.renameAccount,
    "RenameAccountSuccess",
    "名前を保存できませんでした",
  );
}
