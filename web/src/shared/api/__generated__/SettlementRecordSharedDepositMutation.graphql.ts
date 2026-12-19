/**
 * @generated SignedSource<<b6c1249a5a5980f8976ddbae03276c94>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type RecordSharedDepositInput = {
  amountYen: number;
  description?: string | null | undefined;
  householdId: string;
  idempotencyKey: string;
  memberId: string;
  occurredAt: string;
};
export type SettlementRecordSharedDepositMutation$variables = {
  input: RecordSharedDepositInput;
};
export type SettlementRecordSharedDepositMutation$data = {
  readonly recordSharedDeposit: {
    readonly __typename: "RecordFundingUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    readonly __typename: "RecordSharedDepositSuccess";
    readonly depositId: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type SettlementRecordSharedDepositMutation = {
  response: SettlementRecordSharedDepositMutation$data;
  variables: SettlementRecordSharedDepositMutation$variables;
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
    "name": "recordSharedDeposit",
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
            "kind": "ScalarField",
            "name": "depositId",
            "storageKey": null
          }
        ],
        "type": "RecordSharedDepositSuccess",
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
        "type": "RecordFundingUserError",
        "abstractKey": null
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
    "name": "SettlementRecordSharedDepositMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "SettlementRecordSharedDepositMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "a5b6f00996929ca8c38476931fe95871",
    "id": null,
    "metadata": {},
    "name": "SettlementRecordSharedDepositMutation",
    "operationKind": "mutation",
    "text": "mutation SettlementRecordSharedDepositMutation(\n  $input: RecordSharedDepositInput!\n) {\n  recordSharedDeposit(input: $input) {\n    __typename\n    ... on RecordSharedDepositSuccess {\n      depositId\n    }\n    ... on RecordFundingUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "15c7e269df1fb9ce00c68b8cb90c343f";

export default node;
