/**
 * @generated SignedSource<<94259a33f7ae4a06ef3b0b928fa0d745>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type BatchReviewInput = {
  expected?: BatchReviewExpectedInput | null | undefined;
  householdId: string;
  purchases: ReadonlyArray<BatchReviewPurchaseInput>;
  requestId: string;
};
export type BatchReviewPurchaseInput = {
  expectedRevision: number;
  purchaseId: string;
};
export type BatchReviewExpectedInput = {
  count: number;
  lines: ReadonlyArray<BatchReviewExpectedLineInput>;
  sharedAfterYen: number;
  sharedBeforeYen: number;
  totalYen: number;
};
export type BatchReviewExpectedLineInput = {
  afterYen: number;
  beforeYen: number;
  memberId: string;
};
export type ReviewBatchMutation$variables = {
  input: BatchReviewInput;
};
export type ReviewBatchMutation$data = {
  readonly confirmPurchaseBatch: {
    readonly __typename: "BatchReviewSuccess";
    readonly count: number;
    readonly lines: ReadonlyArray<{
      readonly afterYen: number;
      readonly beforeYen: number;
      readonly memberId: string;
    }>;
    readonly sharedAfterYen: number;
    readonly sharedBeforeYen: number;
    readonly totalYen: number;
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
export type ReviewBatchMutation = {
  response: ReviewBatchMutation$data;
  variables: ReviewBatchMutation$variables;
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
    "name": "confirmPurchaseBatch",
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
            "name": "count",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "totalYen",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "sharedBeforeYen",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "sharedAfterYen",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "concreteType": "BatchReviewSettlementLine",
            "kind": "LinkedField",
            "name": "lines",
            "plural": true,
            "selections": [
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "memberId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "beforeYen",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "afterYen",
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "BatchReviewSuccess",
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
    "name": "ReviewBatchMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "ReviewBatchMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "e180f5c052c3aaba5513ff7bcf3d4ca7",
    "id": null,
    "metadata": {},
    "name": "ReviewBatchMutation",
    "operationKind": "mutation",
    "text": "mutation ReviewBatchMutation(\n  $input: BatchReviewInput!\n) {\n  confirmPurchaseBatch(input: $input) {\n    __typename\n    ... on BatchReviewSuccess {\n      count\n      totalYen\n      sharedBeforeYen\n      sharedAfterYen\n      lines {\n        memberId\n        beforeYen\n        afterYen\n      }\n    }\n    ... on ReviewPurchaseUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "5d1f04396f9cc40e5aac1c299483d26d";

export default node;
