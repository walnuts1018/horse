import { graphql } from "react-relay";

import {
  assertGraphQLMutationSuccess,
  commitGraphQLMutation,
  type RenameHouseholdMemberMutation$data,
  type DeleteHouseholdMutation$data,
  type LeaveHouseholdMutation$data,
  type RemoveHouseholdMemberMutation$data,
  type RenameHouseholdMutation$data,
  type TransferHouseholdOwnerMutation$data,
} from "../../../shared/api";

type RemoveHouseholdMemberOperation = {
  response: RemoveHouseholdMemberMutation$data;
  variables: { input: { householdId: string; memberId: string } };
};

type LeaveHouseholdOperation = {
  response: LeaveHouseholdMutation$data;
  variables: { input: { householdId: string } };
};

type DeleteHouseholdOperation = {
  response: DeleteHouseholdMutation$data;
  variables: { input: { householdId: string } };
};

type TransferHouseholdOwnerOperation = {
  response: TransferHouseholdOwnerMutation$data;
  variables: { input: { householdId: string; newOwnerId: string } };
};

type RenameHouseholdMemberOperation = {
  response: RenameHouseholdMemberMutation$data;
  variables: { input: { householdId: string; memberId: string; displayName: string } };
};

type RenameHouseholdOperation = {
  response: RenameHouseholdMutation$data;
  variables: { input: { householdId: string; name: string } };
};

export function removeHouseholdMember(input: {
  householdId: string;
  memberId: string;
}): Promise<void> {
  return commitGraphQLMutation<RemoveHouseholdMemberOperation, void>(
    removeHouseholdMemberMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.removeHouseholdMember,
        "RemoveHouseholdMemberSuccess",
        "メンバーを除名できませんでした",
        "未対応のメンバー除名結果です",
      );
    },
  );
}

export function leaveHousehold(input: { householdId: string }): Promise<void> {
  return commitGraphQLMutation<LeaveHouseholdOperation, void>(
    leaveHouseholdMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.leaveHousehold,
        "LeaveHouseholdSuccess",
        "家計簿から脱退できませんでした",
        "未対応の脱退結果です",
      );
    },
  );
}

export function deleteHousehold(input: { householdId: string }): Promise<void> {
  return commitGraphQLMutation<DeleteHouseholdOperation, void>(
    deleteHouseholdMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.deleteHousehold,
        "DeleteHouseholdSuccess",
        "家計簿を削除できませんでした",
        "未対応の削除結果です",
      );
    },
  );
}

export function transferHouseholdOwner(input: {
  householdId: string;
  newOwnerId: string;
}): Promise<void> {
  return commitGraphQLMutation<TransferHouseholdOwnerOperation, void>(
    transferHouseholdOwnerMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.transferHouseholdOwner,
        "TransferHouseholdOwnerSuccess",
        "オーナーを移譲できませんでした",
        "未対応のオーナー移譲結果です",
      );
    },
  );
}

export function renameHouseholdMember(input: {
  householdId: string;
  memberId: string;
  displayName: string;
}): Promise<{ memberId: string; displayName: string }> {
  return commitGraphQLMutation<
    RenameHouseholdMemberOperation,
    { memberId: string; displayName: string }
  >(renameHouseholdMemberMutation, { input }, (response) => {
    const payload = response.renameHouseholdMember;
    assertGraphQLMutationSuccess(
      payload,
      "RenameHouseholdMemberSuccess",
      "表示名を変更できませんでした",
      "未対応の表示名の変更結果です",
    );
    if (
      payload.__typename !== "RenameHouseholdMemberSuccess" ||
      !payload.memberId ||
      !payload.displayName
    ) {
      throw new Error("表示名を変更できませんでした");
    }
    return {
      memberId: payload.memberId,
      displayName: payload.displayName,
    };
  });
}

export function renameHousehold(input: {
  householdId: string;
  name: string;
}): Promise<{ name: string }> {
  return commitGraphQLMutation<RenameHouseholdOperation, { name: string }>(
    renameHouseholdMutation,
    { input },
    (response) => {
      const payload = response.renameHousehold;
      assertGraphQLMutationSuccess(
        payload,
        "RenameHouseholdSuccess",
        "家計簿名を変更できませんでした",
        "未対応の家計簿名変更結果です",
      );
      if (payload.__typename !== "RenameHouseholdSuccess" || !payload.name) {
        throw new Error("家計簿名を変更できませんでした");
      }
      return { name: payload.name };
    },
  );
}

export const removeHouseholdMemberMutation = graphql`
  mutation RemoveHouseholdMemberMutation($input: RemoveHouseholdMemberInput!) {
    removeHouseholdMember(input: $input) {
      __typename
      ... on RemoveHouseholdMemberSuccess {
        householdId
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export const leaveHouseholdMutation = graphql`
  mutation LeaveHouseholdMutation($input: LeaveHouseholdInput!) {
    leaveHousehold(input: $input) {
      __typename
      ... on LeaveHouseholdSuccess {
        householdId
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export const transferHouseholdOwnerMutation = graphql`
  mutation TransferHouseholdOwnerMutation($input: TransferHouseholdOwnerInput!) {
    transferHouseholdOwner(input: $input) {
      __typename
      ... on TransferHouseholdOwnerSuccess {
        householdId
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export const renameHouseholdMemberMutation = graphql`
  mutation RenameHouseholdMemberMutation($input: RenameHouseholdMemberInput!) {
    renameHouseholdMember(input: $input) {
      __typename
      ... on RenameHouseholdMemberSuccess {
        householdId
        memberId
        displayName
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export const renameHouseholdMutation = graphql`
  mutation RenameHouseholdMutation($input: RenameHouseholdInput!) {
    renameHousehold(input: $input) {
      __typename
      ... on RenameHouseholdSuccess {
        householdId
        name
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

export const deleteHouseholdMutation = graphql`
  mutation DeleteHouseholdMutation($input: DeleteHouseholdInput!) {
    deleteHousehold(input: $input) {
      __typename
      ... on DeleteHouseholdSuccess {
        householdId
      }
      ... on DeleteHouseholdUserError {
        code
        message
      }
    }
  }
`;
