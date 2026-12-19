/**
 * @generated SignedSource<<16aa730bfc28f426c18af1d76705ca30>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type PurchasePayerKind = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type CorrectRecordedPurchaseInput = {
  expectedRevision: number;
  householdId: string;
  idempotencyKey: string;
  memberAllocations?: ReadonlyArray<MemberAllocationInput> | null | undefined;
  payer?: PurchasePayerInput | null | undefined;
  purchaseId: string;
  reason: string;
  replacementTotalYen: number;
};
export type PurchasePayerInput = {
  kind: PurchasePayerKind;
  memberId?: string | null | undefined;
};
export type MemberAllocationInput = {
  memberId: string;
  weight: number;
};
export type CorrectRecordedPurchaseMutation$variables = {
  input: CorrectRecordedPurchaseInput;
};
export type CorrectRecordedPurchaseMutation$data = {
  readonly correctRecordedPurchase: {
    readonly __typename: "CreatePurchaseSuccess";
    readonly result: {
      readonly id: string;
      readonly revision: number;
    };
  } | {
    readonly __typename: "CreatePurchaseUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type CorrectRecordedPurchaseMutation = {
  response: CorrectRecordedPurchaseMutation$data;
  variables: CorrectRecordedPurchaseMutation$variables;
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
    "name": "correctRecordedPurchase",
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
            "concreteType": "Purchase",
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
                "name": "revision",
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "CreatePurchaseSuccess",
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
        "type": "CreatePurchaseUserError",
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
    "name": "CorrectRecordedPurchaseMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "CorrectRecordedPurchaseMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "c9b54e01582102a7e745024ddefc3cb6",
    "id": null,
    "metadata": {},
    "name": "CorrectRecordedPurchaseMutation",
    "operationKind": "mutation",
    "text": "mutation CorrectRecordedPurchaseMutation(\n  $input: CorrectRecordedPurchaseInput!\n) {\n  correctRecordedPurchase(input: $input) {\n    __typename\n    ... on CreatePurchaseSuccess {\n      result {\n        id\n        revision\n      }\n    }\n    ... on CreatePurchaseUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "decc32b57620973fec60da25ee0ed781";

export default node;
