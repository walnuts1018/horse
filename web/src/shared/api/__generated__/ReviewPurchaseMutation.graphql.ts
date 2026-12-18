/**
 * @generated SignedSource<<b5057c8476fcbd0b5208c868a47ac117>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type ReviewPurchaseDecision = "CONFIRM" | "REJECT" | "%future added value";
export type ReviewPurchaseStatus = "CONFIRMED" | "PENDING" | "REJECTED" | "%future added value";
export type ReviewPurchaseInput = {
  confirmUnknownPayment?: boolean;
  decision: ReviewPurchaseDecision;
  expectedRevision: number;
  idempotencyKey: string;
  purchaseId: string;
};
export type ReviewPurchaseMutation$variables = {
  input: ReviewPurchaseInput;
};
export type ReviewPurchaseMutation$data = {
  readonly reviewPurchase: {
    readonly __typename: "ReviewPurchaseSuccess";
    readonly purchaseId: string;
    readonly reviewStatus: ReviewPurchaseStatus;
    readonly revision: number;
  } | {
    readonly __typename: "ReviewPurchaseUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type ReviewPurchaseMutation = {
  response: ReviewPurchaseMutation$data;
  variables: ReviewPurchaseMutation$variables;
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
    "name": "reviewPurchase",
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
            "name": "purchaseId",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "revision",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "reviewStatus",
            "storageKey": null
          }
        ],
        "type": "ReviewPurchaseSuccess",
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
        "type": "ReviewPurchaseUserError",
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
    "name": "ReviewPurchaseMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "ReviewPurchaseMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "9f88f10f57707262a57fa90320d125d8",
    "id": null,
    "metadata": {},
    "name": "ReviewPurchaseMutation",
    "operationKind": "mutation",
    "text": "mutation ReviewPurchaseMutation(\n  $input: ReviewPurchaseInput!\n) {\n  reviewPurchase(input: $input) {\n    __typename\n    ... on ReviewPurchaseSuccess {\n      purchaseId\n      revision\n      reviewStatus\n    }\n    ... on ReviewPurchaseUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "b1678549567e5ba3dc78b069a5f208ee";

export default node;
