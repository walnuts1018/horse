/**
 * @generated SignedSource<<fa4d0b3033a0d2f5de352bc9ebec4323>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type PurchaseDatePrecision = "DATE_ONLY" | "DATE_TIME" | "%future added value";
export type PurchasePayerKind = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type EditPendingPurchaseInput = {
  datePrecision?: PurchaseDatePrecision | null | undefined;
  expectedRevision: number;
  householdId: string;
  idempotencyKey: string;
  items: ReadonlyArray<EditPendingPurchaseItemInput>;
  merchant: string;
  occurredAt: string;
  purchaseId: string;
  recording: PurchaseRecordingInput;
};
export type PurchaseRecordingInput = {
  memberAllocations?: ReadonlyArray<MemberAllocationInput> | null | undefined;
  payer?: PurchasePayerInput | null | undefined;
  paymentIdentifier?: string | null | undefined;
};
export type PurchasePayerInput = {
  kind: PurchasePayerKind;
  memberId?: string | null | undefined;
};
export type MemberAllocationInput = {
  memberId: string;
  weight: number;
};
export type EditPendingPurchaseItemInput = {
  id?: string | null | undefined;
  value: PurchaseItemInput;
};
export type PurchaseItemInput = {
  allocations?: ReadonlyArray<CreatePurchaseAllocationInput> | null | undefined;
  amountYen: number;
  categoryId?: string | null | undefined;
  memberAllocations?: ReadonlyArray<MemberAllocationInput> | null | undefined;
  name: string;
  printedUnitPrice?: CreatePurchasePrintedUnitPriceInput | null | undefined;
  productVariantId?: string | null | undefined;
  quantity?: CreatePurchaseQuantityInput | null | undefined;
};
export type CreatePurchaseQuantityInput = {
  denominator: string;
  numerator: string;
  unit: string;
};
export type CreatePurchasePrintedUnitPriceInput = {
  amountYen: number;
  basis: CreatePurchaseQuantityInput;
};
export type CreatePurchaseAllocationInput = {
  poolId: string;
  weight: number;
};
export type EditPendingPurchaseMutation$variables = {
  input: EditPendingPurchaseInput;
};
export type EditPendingPurchaseMutation$data = {
  readonly editPendingPurchase: {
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
export type EditPendingPurchaseMutation = {
  response: EditPendingPurchaseMutation$data;
  variables: EditPendingPurchaseMutation$variables;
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
    "name": "editPendingPurchase",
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
    "name": "EditPendingPurchaseMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "EditPendingPurchaseMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "53aa6f689626d2cff6974d4de4739b4e",
    "id": null,
    "metadata": {},
    "name": "EditPendingPurchaseMutation",
    "operationKind": "mutation",
    "text": "mutation EditPendingPurchaseMutation(\n  $input: EditPendingPurchaseInput!\n) {\n  editPendingPurchase(input: $input) {\n    __typename\n    ... on CreatePurchaseSuccess {\n      result {\n        id\n        revision\n      }\n    }\n    ... on CreatePurchaseUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "b77a50cb96148795f6d266b8954d57ef";

export default node;
