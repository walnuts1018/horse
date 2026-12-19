/**
 * @generated SignedSource<<1a4cb2db99aa12cdb8bdeaf3dd19093d>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type PurchaseDatePrecision = "DATE_ONLY" | "DATE_TIME" | "%future added value";
export type PurchaseOrigin = "AI" | "MANUAL" | "UNKNOWN" | "%future added value";
export type PurchasePayerKind = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type PurchaseStatus = "CLOSED" | "DRAFT" | "POSTED" | "%future added value";
export type CreatePurchaseInput = {
  datePrecision?: PurchaseDatePrecision | null | undefined;
  householdId: string;
  idempotencyKey: string;
  items: ReadonlyArray<PurchaseItemInput>;
  manualAmountOverrideReason?: string | null | undefined;
  merchant: string;
  occurredAt: string;
  origin?: PurchaseOrigin | null | undefined;
  paymentAllocations?: ReadonlyArray<CreatePurchasePaymentInput> | null | undefined;
  receiptCandidateId?: string | null | undefined;
  recording?: PurchaseRecordingInput | null | undefined;
  sourceDocumentId?: string | null | undefined;
  sourceReference?: string | null | undefined;
};
export type CreatePurchasePaymentInput = {
  amountYen: number;
  paymentAccountId: string;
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
export type CreateAndPostPurchaseMutation$variables = {
  input: CreatePurchaseInput;
};
export type CreateAndPostPurchaseMutation$data = {
  readonly createAndPostPurchase: {
    readonly __typename: "CreateAndPostPurchaseSuccess";
    readonly result: {
      readonly id: string;
      readonly items: ReadonlyArray<{
        readonly allocations: ReadonlyArray<{
          readonly amountYen: number;
          readonly poolId: string;
          readonly poolName: string;
          readonly weight: number;
        }>;
        readonly amountYen: number;
        readonly categoryId: string | null | undefined;
        readonly currency: string;
        readonly effectiveUnitPrice: {
          readonly denominatorYen: string;
          readonly numeratorYen: string;
        } | null | undefined;
        readonly id: string;
        readonly memberAllocations: ReadonlyArray<{
          readonly amountYen: number;
          readonly memberId: string;
          readonly weight: number;
        }>;
        readonly name: string;
        readonly printedUnitPrice: {
          readonly amountYen: number;
          readonly basis: {
            readonly denominator: string;
            readonly numerator: string;
            readonly unit: string;
          };
        } | null | undefined;
        readonly productVariantId: string | null | undefined;
        readonly quantity: {
          readonly denominator: string;
          readonly numerator: string;
          readonly unit: string;
        } | null | undefined;
        readonly remainingRefundableAmountYen: number;
        readonly revision: number;
        readonly tags: ReadonlyArray<{
          readonly archived: boolean;
          readonly householdId: string;
          readonly id: string;
          readonly name: string;
          readonly revision: number;
        }>;
      }>;
      readonly revision: number;
      readonly status: PurchaseStatus;
    };
  } | {
    readonly __typename: "CreateAndPostPurchaseUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type CreateAndPostPurchaseMutation = {
  response: CreateAndPostPurchaseMutation$data;
  variables: CreateAndPostPurchaseMutation$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "input"
  }
],
v1 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "id",
  "storageKey": null
},
v2 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "revision",
  "storageKey": null
},
v3 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "name",
  "storageKey": null
},
v4 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "amountYen",
  "storageKey": null
},
v5 = [
  {
    "alias": null,
    "args": null,
    "kind": "ScalarField",
    "name": "numerator",
    "storageKey": null
  },
  {
    "alias": null,
    "args": null,
    "kind": "ScalarField",
    "name": "denominator",
    "storageKey": null
  },
  {
    "alias": null,
    "args": null,
    "kind": "ScalarField",
    "name": "unit",
    "storageKey": null
  }
],
v6 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "weight",
  "storageKey": null
},
v7 = [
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
    "name": "createAndPostPurchase",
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
              (v1/*:: as any*/),
              (v2/*:: as any*/),
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "status",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "PurchaseItem",
                "kind": "LinkedField",
                "name": "items",
                "plural": true,
                "selections": [
                  (v1/*:: as any*/),
                  (v3/*:: as any*/),
                  (v4/*:: as any*/),
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "remainingRefundableAmountYen",
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "currency",
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "PurchaseQuantity",
                    "kind": "LinkedField",
                    "name": "quantity",
                    "plural": false,
                    "selections": (v5/*:: as any*/),
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "PrintedUnitPrice",
                    "kind": "LinkedField",
                    "name": "printedUnitPrice",
                    "plural": false,
                    "selections": [
                      (v4/*:: as any*/),
                      {
                        "alias": null,
                        "args": null,
                        "concreteType": "PurchaseQuantity",
                        "kind": "LinkedField",
                        "name": "basis",
                        "plural": false,
                        "selections": (v5/*:: as any*/),
                        "storageKey": null
                      }
                    ],
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "EffectiveUnitPrice",
                    "kind": "LinkedField",
                    "name": "effectiveUnitPrice",
                    "plural": false,
                    "selections": [
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "numeratorYen",
                        "storageKey": null
                      },
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "denominatorYen",
                        "storageKey": null
                      }
                    ],
                    "storageKey": null
                  },
                  (v2/*:: as any*/),
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "categoryId",
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "productVariantId",
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "MemberPurchaseAllocation",
                    "kind": "LinkedField",
                    "name": "memberAllocations",
                    "plural": true,
                    "selections": [
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "memberId",
                        "storageKey": null
                      },
                      (v6/*:: as any*/),
                      (v4/*:: as any*/)
                    ],
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "PurchaseItemAllocation",
                    "kind": "LinkedField",
                    "name": "allocations",
                    "plural": true,
                    "selections": [
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "poolId",
                        "storageKey": null
                      },
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "poolName",
                        "storageKey": null
                      },
                      (v6/*:: as any*/),
                      (v4/*:: as any*/)
                    ],
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "Tag",
                    "kind": "LinkedField",
                    "name": "tags",
                    "plural": true,
                    "selections": [
                      (v1/*:: as any*/),
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "householdId",
                        "storageKey": null
                      },
                      (v3/*:: as any*/),
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "archived",
                        "storageKey": null
                      },
                      (v2/*:: as any*/)
                    ],
                    "storageKey": null
                  }
                ],
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "CreateAndPostPurchaseSuccess",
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
        "type": "CreateAndPostPurchaseUserError",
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
    "name": "CreateAndPostPurchaseMutation",
    "selections": (v7/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "CreateAndPostPurchaseMutation",
    "selections": (v7/*:: as any*/)
  },
  "params": {
    "cacheID": "7fd34924127af218998acbba0e0a6292",
    "id": null,
    "metadata": {},
    "name": "CreateAndPostPurchaseMutation",
    "operationKind": "mutation",
    "text": "mutation CreateAndPostPurchaseMutation(\n  $input: CreatePurchaseInput!\n) {\n  createAndPostPurchase(input: $input) {\n    __typename\n    ... on CreateAndPostPurchaseSuccess {\n      result {\n        id\n        revision\n        status\n        items {\n          id\n          name\n          amountYen\n          remainingRefundableAmountYen\n          currency\n          quantity {\n            numerator\n            denominator\n            unit\n          }\n          printedUnitPrice {\n            amountYen\n            basis {\n              numerator\n              denominator\n              unit\n            }\n          }\n          effectiveUnitPrice {\n            numeratorYen\n            denominatorYen\n          }\n          revision\n          categoryId\n          productVariantId\n          memberAllocations {\n            memberId\n            weight\n            amountYen\n          }\n          allocations {\n            poolId\n            poolName\n            weight\n            amountYen\n          }\n          tags {\n            id\n            householdId\n            name\n            archived\n            revision\n          }\n        }\n      }\n    }\n    ... on CreateAndPostPurchaseUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "b95dd853d9b5caf0d6af8d611883f8c5";

export default node;
