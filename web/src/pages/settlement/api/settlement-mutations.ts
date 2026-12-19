import { graphql } from "react-relay";

import {
  assertGraphQLMutationSuccess,
  commitGraphQLMutation,
  commitGraphQLMutationResult,
  type SettlementClosePeriodMutation,
  type SettlementRecordFundingMutation,
  type SettlementRecordRepaymentMutation,
  type SettlementRecordSharedDepositMutation,
  type SettlementRecordTransferMutation,
} from "../../../shared/api";

export async function recordSettlementFunding(
  input: SettlementRecordFundingMutation["variables"]["input"],
): Promise<void> {
  await commitGraphQLMutationResult<SettlementRecordFundingMutation, unknown>(
    recordSettlementFundingMutation,
    { input },
    (response) => response.recordFunding,
    "RecordFundingSuccess",
    "入金を記録できませんでした",
  );
}

export async function recordSharedDeposit(
  input: SettlementRecordSharedDepositMutation["variables"]["input"],
): Promise<void> {
  await commitGraphQLMutation<SettlementRecordSharedDepositMutation, void>(
    recordSharedDepositMutation,
    { input },
    (response) => {
      assertGraphQLMutationSuccess(
        response.recordSharedDeposit,
        "RecordSharedDepositSuccess",
        "入金を記録できませんでした",
      );
    },
  );
}

const recordSharedDepositMutation = graphql`
  mutation SettlementRecordSharedDepositMutation($input: RecordSharedDepositInput!) {
    recordSharedDeposit(input: $input) {
      __typename
      ... on RecordSharedDepositSuccess {
        depositId
      }
      ... on RecordFundingUserError {
        code
        message
      }
    }
  }
`;

export async function closeSettlementPeriod(
  input: SettlementClosePeriodMutation["variables"]["input"],
): Promise<void> {
  await commitGraphQLMutationResult<SettlementClosePeriodMutation, unknown>(
    closeSettlementPeriodMutation,
    { input },
    (response) => response.closePeriod,
    "ClosePeriodSuccess",
    "精算期間を締められませんでした",
  );
}

export async function recordSettlementTransfer(
  input: SettlementRecordTransferMutation["variables"]["input"],
): Promise<void> {
  await commitGraphQLMutationResult<SettlementRecordTransferMutation, unknown>(
    recordSettlementTransferMutation,
    { input },
    (response) => response.recordTransfer,
    "RecordTransferSuccess",
    "送金を記録できませんでした",
  );
}

export async function recordSettlementRepayment(
  input: SettlementRecordRepaymentMutation["variables"]["input"],
): Promise<void> {
  await commitGraphQLMutationResult<SettlementRecordRepaymentMutation, unknown>(
    recordSettlementRepaymentMutation,
    { input },
    (response) => response.recordRepayment,
    "RecordRepaymentSuccess",
    "返済を記録できませんでした",
  );
}

const recordSettlementFundingMutation = graphql`
  mutation SettlementRecordFundingMutation($input: RecordFundingInput!) {
    recordFunding(input: $input) {
      __typename
      ... on RecordFundingSuccess {
        result {
          id
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

const closeSettlementPeriodMutation = graphql`
  mutation SettlementClosePeriodMutation($input: ClosePeriodInput!) {
    closePeriod(input: $input) {
      __typename
      ... on ClosePeriodSuccess {
        result {
          __typename
          id
          period
          revision
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

const recordSettlementTransferMutation = graphql`
  mutation SettlementRecordTransferMutation($input: RecordTransferInput!) {
    recordTransfer(input: $input) {
      __typename
      ... on RecordTransferSuccess {
        result {
          id
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

const recordSettlementRepaymentMutation = graphql`
  mutation SettlementRecordRepaymentMutation($input: RecordRepaymentInput!) {
    recordRepayment(input: $input) {
      __typename
      ... on RecordRepaymentSuccess {
        result {
          id
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;
