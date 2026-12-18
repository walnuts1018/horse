/**
 * @generated SignedSource<<d267f5be61b749a47512ec789dc8f67c>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type AccountKind = "BANK" | "CARD" | "CASH" | "OTHER" | "%future added value";
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type CreateAccountInput = {
  cardLast4?: string | null | undefined;
  householdId: string;
  kind: AccountKind;
  name: string;
  openingBalance?: AccountOpeningBalanceInput | null | undefined;
  poolId?: string | null | undefined;
};
export type AccountOpeningBalanceInput = {
  amountYen: number;
  at: string;
};
export type CreatePurchasePaymentAccountMutation$variables = {
  input: CreateAccountInput;
};
export type CreatePurchasePaymentAccountMutation$data = {
  readonly createAccount: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly message?: string;
    readonly result?: {
      readonly cardLast4: string | null | undefined;
      readonly id: string;
      readonly kind: AccountKind;
      readonly name: string;
      readonly poolId: string | null | undefined;
    };
  };
};
export type CreatePurchasePaymentAccountMutation = {
  response: CreatePurchasePaymentAccountMutation$data;
  variables: CreatePurchasePaymentAccountMutation$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "input"
  }
],
v1 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "input",
        "variableName": "input"
      }
    ],
    "concreteType": null,
    "kind": "LinkedField",
    "name": "createAccount",
    "plural": false,
    "selections": [
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "__typename",
        "storageKey": null
      },
      {
        "kind": "InlineFragment",
        "selections": [
          {
            "alias": null,
            "args": null,
            "concreteType": "Account",
            "kind": "LinkedField",
            "name": "result",
            "plural": false,
            "selections": [
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "id",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "name",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "kind",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "cardLast4",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "poolId",
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "CreateAccountSuccess",
        "abstractKey": null
      },
      {
        "kind": "InlineFragment",
        "selections": [
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "code",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "message",
            "storageKey": null
          }
        ],
        "type": "MutationError",
        "abstractKey": "__isMutationError"
      }
    ],
    "storageKey": null
  }
];
return {
  "fragment": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Fragment",
    "metadata": null,
    "name": "CreatePurchasePaymentAccountMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "CreatePurchasePaymentAccountMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "aa932a83578bd140014d0c61b4a137fc",
    "id": null,
    "metadata": {},
    "name": "CreatePurchasePaymentAccountMutation",
    "operationKind": "mutation",
    "text": "mutation CreatePurchasePaymentAccountMutation(\n  $input: CreateAccountInput!\n) {\n  createAccount(input: $input) {\n    __typename\n    ... on CreateAccountSuccess {\n      result {\n        id\n        name\n        kind\n        cardLast4\n        poolId\n      }\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "cca6ee19a2fecd4232810e81dc44567e";

export default node;
