import {
  MutationUserError,
  useTypedGraphqlMutation,
  type LinkStatementAccountIncomeMutation,
  type LinkStatementAccountIncomeMutation$data,
  type LinkStatementAccountMovementMutation,
  type LinkStatementAccountMovementMutation$data,
  type LinkStatementTransferMutation,
  type LinkStatementTransferMutation$data,
} from "../../../shared/api";
import {
  linkStatementAccountIncomeMutation,
  linkStatementAccountMovementMutation,
  linkStatementTransferMutation,
} from "./operations";

type MutationPayload<TResult> = {
  readonly __typename: string;
  readonly code?: string;
  readonly message?: string;
  readonly result?: TResult | null;
};

function readLedgerMutationResult<TResult>(
  payload: MutationPayload<TResult>,
  failureMessage: string,
) {
  if (payload.__typename.endsWith("Success")) {
    if (payload.result == null) throw new Error(failureMessage);
    return payload.result;
  }
  if (payload.__typename.endsWith("Error")) {
    throw new MutationUserError(payload.message ?? failureMessage, payload.code);
  }
  throw new Error(failureMessage);
}

export function useLinkStatementTransferMutation() {
  return useTypedGraphqlMutation<
    LinkStatementTransferMutation,
    {
      linkStatementTransfer: Extract<
        LinkStatementTransferMutation$data["linkStatementTransfer"],
        { readonly result: unknown }
      >["result"];
    }
  >(linkStatementTransferMutation, ({ linkStatementTransfer }) => ({
    linkStatementTransfer: readLedgerMutationResult(
      linkStatementTransfer,
      "送金へ明細を紐付けできませんでした",
    ),
  }));
}

export function useLinkStatementAccountMovementMutation() {
  return useTypedGraphqlMutation<
    LinkStatementAccountMovementMutation,
    {
      linkStatementAccountMovement: Extract<
        LinkStatementAccountMovementMutation$data["linkStatementAccountMovement"],
        { readonly result: unknown }
      >["result"];
    }
  >(linkStatementAccountMovementMutation, ({ linkStatementAccountMovement }) => ({
    linkStatementAccountMovement: readLedgerMutationResult(
      linkStatementAccountMovement,
      "口座移動へ明細を紐付けできませんでした",
    ),
  }));
}

export function useLinkStatementAccountIncomeMutation() {
  return useTypedGraphqlMutation<
    LinkStatementAccountIncomeMutation,
    {
      linkStatementAccountIncome: Extract<
        LinkStatementAccountIncomeMutation$data["linkStatementAccountIncome"],
        { readonly result: unknown }
      >["result"];
    }
  >(linkStatementAccountIncomeMutation, ({ linkStatementAccountIncome }) => ({
    linkStatementAccountIncome: readLedgerMutationResult(
      linkStatementAccountIncome,
      "外部入金へ明細を紐付けできませんでした",
    ),
  }));
}
