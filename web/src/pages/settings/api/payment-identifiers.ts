import { fetchQuery, graphql } from "react-relay";

import type { PaymentIdentifiersDeleteMutation } from "../../../shared/api/__generated__/PaymentIdentifiersDeleteMutation.graphql";
import type { PaymentIdentifiersQuery } from "../../../shared/api/__generated__/PaymentIdentifiersQuery.graphql";
import type { PaymentIdentifiersSaveMutation } from "../../../shared/api/__generated__/PaymentIdentifiersSaveMutation.graphql";

import { commitGraphQLMutation, getRelayEnvironment } from "../../../shared/api";

export type Identifier = PaymentIdentifiersQuery["response"]["paymentIdentifiers"][number];
export type IdentifierInput = PaymentIdentifiersSaveMutation["variables"]["input"];

const query = graphql`
  query PaymentIdentifiersQuery($householdId: ID!) {
    paymentIdentifiers(householdId: $householdId) {
      id
      label
      payer
      memberId
      usedByMemberId
    }
  }
`;

const saveMutation = graphql`
  mutation PaymentIdentifiersSaveMutation($input: SavePaymentIdentifierInput!) {
    savePaymentIdentifier(input: $input) {
      id
      label
      payer
      memberId
      usedByMemberId
    }
  }
`;

const deleteMutation = graphql`
  mutation PaymentIdentifiersDeleteMutation($householdId: ID!, $id: ID!) {
    deletePaymentIdentifier(householdId: $householdId, id: $id)
  }
`;

export async function readPaymentIdentifiers(householdId: string) {
  const data = await fetchQuery<PaymentIdentifiersQuery>(
    getRelayEnvironment(),
    query,
    { householdId },
    { fetchPolicy: "network-only" },
  ).toPromise();
  if (!data) throw new Error("一覧を取得できませんでした");
  return data.paymentIdentifiers;
}

export function savePaymentIdentifier(input: IdentifierInput) {
  return commitGraphQLMutation<PaymentIdentifiersSaveMutation, Identifier>(
    saveMutation,
    { input },
    (data) => data.savePaymentIdentifier,
  );
}

export function deletePaymentIdentifier(householdId: string, id: string) {
  return commitGraphQLMutation<PaymentIdentifiersDeleteMutation, boolean>(
    deleteMutation,
    { householdId, id },
    (data) => data.deletePaymentIdentifier,
  );
}
