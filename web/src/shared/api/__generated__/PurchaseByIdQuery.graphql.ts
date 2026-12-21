/**
 * @generated SignedSource<<e2a0c5c3cd517fa8e9cd2570fe739970>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type PurchaseDatePrecision = "DATE_ONLY" | "DATE_TIME" | "%future added value";
export type PurchaseOrigin = "AI" | "MANUAL" | "UNKNOWN" | "%future added value";
export type PurchasePayerKind = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type PurchaseStatus = "CLOSED" | "DRAFT" | "POSTED" | "%future added value";
export type ReviewPurchaseStatus = "CONFIRMED" | "DELETED" | "PENDING" | "REJECTED" | "%future added value";
export type SourceKind = "BANK" | "CARD" | "EMAIL" | "ORDER" | "RECEIPT" | "%future added value";
export type PurchaseByIdQuery$variables = {
  id: string;
};
export type PurchaseByIdQuery$data = {
  readonly node: {
    readonly purchase: {
      readonly correctionAmountYen: number;
      readonly correctionCount: number;
      readonly createdAt: string;
      readonly datePrecision: PurchaseDatePrecision;
      readonly effectiveSettlement: {
        readonly memberAmounts: ReadonlyArray<{
          readonly amountYen: number;
          readonly memberId: string;
        }>;
        readonly payer: {
          readonly kind: PurchasePayerKind;
          readonly memberId: string | null | undefined;
        };
        readonly totalYen: number;
      } | null | undefined;
      readonly hasEvidence: boolean;
      readonly householdId: string;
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
      readonly merchant: string;
      readonly occurredAt: string;
      readonly origin: PurchaseOrigin;
      readonly payer: {
        readonly kind: PurchasePayerKind;
        readonly memberId: string | null | undefined;
      } | null | undefined;
      readonly paymentAllocations: ReadonlyArray<{
        readonly account: {
          readonly id: string;
          readonly name: string;
        };
        readonly amountYen: number;
        readonly paymentAccountId: string;
      }>;
      readonly recordedAdjustments: ReadonlyArray<{
        readonly amountDeltaYen: number;
        readonly cancelledItemId: string | null | undefined;
        readonly id: string;
        readonly occurredAt: string;
        readonly reason: string;
      }>;
      readonly remainingRefundableAmountYen: number;
      readonly reviewStatus: ReviewPurchaseStatus;
      readonly revision: number;
      readonly sourceKinds: ReadonlyArray<SourceKind>;
      readonly status: PurchaseStatus;
      readonly totalYen: number;
      readonly updatedAt: string;
    } | null | undefined;
  } | null | undefined;
};
export type PurchaseByIdQuery = {
  response: PurchaseByIdQuery$data;
  variables: PurchaseByIdQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "id"
  }
],
v1 = [
  {
    "kind": "Variable",
    "name": "id",
    "variableName": "id"
  }
],
v2 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "id",
  "storageKey": null
},
v3 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "householdId",
  "storageKey": null
},
v4 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "occurredAt",
  "storageKey": null
},
v5 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "datePrecision",
  "storageKey": null
},
v6 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "merchant",
  "storageKey": null
},
v7 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "origin",
  "storageKey": null
},
v8 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "hasEvidence",
  "storageKey": null
},
v9 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "sourceKinds",
  "storageKey": null
},
v10 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "memberId",
  "storageKey": null
},
v11 = {
  "alias": null,
  "args": null,
  "concreteType": "PurchasePayer",
  "kind": "LinkedField",
  "name": "payer",
  "plural": false,
  "selections": [
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "kind",
      "storageKey": null
    },
    (v10/*:: as any*/)
  ],
  "storageKey": null
},
v12 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "totalYen",
  "storageKey": null
},
v13 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "amountYen",
  "storageKey": null
},
v14 = {
  "alias": null,
  "args": null,
  "concreteType": "EffectivePurchaseSettlement",
  "kind": "LinkedField",
  "name": "effectiveSettlement",
  "plural": false,
  "selections": [
    (v11/*:: as any*/),
    (v12/*:: as any*/),
    {
      "alias": null,
      "args": null,
      "concreteType": "EffectivePurchaseMemberAmount",
      "kind": "LinkedField",
      "name": "memberAmounts",
      "plural": true,
      "selections": [
        (v10/*:: as any*/),
        (v13/*:: as any*/)
      ],
      "storageKey": null
    }
  ],
  "storageKey": null
},
v15 = {
  "alias": null,
  "args": null,
  "concreteType": "RecordedPurchaseAdjustment",
  "kind": "LinkedField",
  "name": "recordedAdjustments",
  "plural": true,
  "selections": [
    (v2/*:: as any*/),
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "cancelledItemId",
      "storageKey": null
    },
    (v4/*:: as any*/),
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "amountDeltaYen",
      "storageKey": null
    },
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "reason",
      "storageKey": null
    }
  ],
  "storageKey": null
},
v16 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "name",
  "storageKey": null
},
v17 = {
  "alias": null,
  "args": null,
  "concreteType": "PurchasePayment",
  "kind": "LinkedField",
  "name": "paymentAllocations",
  "plural": true,
  "selections": [
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "paymentAccountId",
      "storageKey": null
    },
    (v13/*:: as any*/),
    {
      "alias": null,
      "args": null,
      "concreteType": "Account",
      "kind": "LinkedField",
      "name": "account",
      "plural": false,
      "selections": [
        (v2/*:: as any*/),
        (v16/*:: as any*/)
      ],
      "storageKey": null
    }
  ],
  "storageKey": null
},
v18 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "remainingRefundableAmountYen",
  "storageKey": null
},
v19 = [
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
v20 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "revision",
  "storageKey": null
},
v21 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "weight",
  "storageKey": null
},
v22 = {
  "alias": null,
  "args": null,
  "concreteType": "PurchaseItem",
  "kind": "LinkedField",
  "name": "items",
  "plural": true,
  "selections": [
    (v2/*:: as any*/),
    (v16/*:: as any*/),
    (v13/*:: as any*/),
    (v18/*:: as any*/),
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
      "selections": (v19/*:: as any*/),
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
        (v13/*:: as any*/),
        {
          "alias": null,
          "args": null,
          "concreteType": "PurchaseQuantity",
          "kind": "LinkedField",
          "name": "basis",
          "plural": false,
          "selections": (v19/*:: as any*/),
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
    (v20/*:: as any*/),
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
        (v10/*:: as any*/),
        (v21/*:: as any*/),
        (v13/*:: as any*/)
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
        (v21/*:: as any*/),
        (v13/*:: as any*/)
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
        (v2/*:: as any*/),
        (v3/*:: as any*/),
        (v16/*:: as any*/),
        {
          "alias": null,
          "args": null,
          "kind": "ScalarField",
          "name": "archived",
          "storageKey": null
        },
        (v20/*:: as any*/)
      ],
      "storageKey": null
    }
  ],
  "storageKey": null
},
v23 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "correctionAmountYen",
  "storageKey": null
},
v24 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "correctionCount",
  "storageKey": null
},
v25 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "status",
  "storageKey": null
},
v26 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "reviewStatus",
  "storageKey": null
},
v27 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "createdAt",
  "storageKey": null
},
v28 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "updatedAt",
  "storageKey": null
};
return {
  "fragment": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Fragment",
    "metadata": null,
    "name": "PurchaseByIdQuery",
    "selections": [
      {
        "alias": null,
        "args": (v1/*:: as any*/),
        "concreteType": null,
        "kind": "LinkedField",
        "name": "node",
        "plural": false,
        "selections": [
          {
            "fragment": {
              "kind": "InlineFragment",
              "selections": [
                (v2/*:: as any*/),
                (v3/*:: as any*/),
                (v4/*:: as any*/),
                (v5/*:: as any*/),
                (v6/*:: as any*/),
                (v7/*:: as any*/),
                (v8/*:: as any*/),
                (v9/*:: as any*/),
                (v11/*:: as any*/),
                (v14/*:: as any*/),
                (v15/*:: as any*/),
                (v17/*:: as any*/),
                (v22/*:: as any*/),
                (v12/*:: as any*/),
                (v23/*:: as any*/),
                (v24/*:: as any*/),
                (v18/*:: as any*/),
                (v20/*:: as any*/),
                (v25/*:: as any*/),
                (v26/*:: as any*/),
                (v27/*:: as any*/),
                (v28/*:: as any*/)
              ],
              "type": "Purchase",
              "abstractKey": null
            },
            "kind": "AliasedInlineFragmentSpread",
            "name": "purchase"
          }
        ],
        "storageKey": null
      }
    ],
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "PurchaseByIdQuery",
    "selections": [
      {
        "alias": null,
        "args": (v1/*:: as any*/),
        "concreteType": null,
        "kind": "LinkedField",
        "name": "node",
        "plural": false,
        "selections": [
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "__typename",
            "storageKey": null
          },
          (v2/*:: as any*/),
          {
            "kind": "InlineFragment",
            "selections": [
              (v3/*:: as any*/),
              (v4/*:: as any*/),
              (v5/*:: as any*/),
              (v6/*:: as any*/),
              (v7/*:: as any*/),
              (v8/*:: as any*/),
              (v9/*:: as any*/),
              (v11/*:: as any*/),
              (v14/*:: as any*/),
              (v15/*:: as any*/),
              (v17/*:: as any*/),
              (v22/*:: as any*/),
              (v12/*:: as any*/),
              (v23/*:: as any*/),
              (v24/*:: as any*/),
              (v18/*:: as any*/),
              (v20/*:: as any*/),
              (v25/*:: as any*/),
              (v26/*:: as any*/),
              (v27/*:: as any*/),
              (v28/*:: as any*/)
            ],
            "type": "Purchase",
            "abstractKey": null
          }
        ],
        "storageKey": null
      }
    ]
  },
  "params": {
    "cacheID": "8ecd0cde8ff6b3b06e31d7692ca39c80",
    "id": null,
    "metadata": {},
    "name": "PurchaseByIdQuery",
    "operationKind": "query",
    "text": "query PurchaseByIdQuery(\n  $id: ID!\n) {\n  node(id: $id) {\n    __typename\n    ... on Purchase {\n      id\n      householdId\n      occurredAt\n      datePrecision\n      merchant\n      origin\n      hasEvidence\n      sourceKinds\n      payer {\n        kind\n        memberId\n      }\n      effectiveSettlement {\n        payer {\n          kind\n          memberId\n        }\n        totalYen\n        memberAmounts {\n          memberId\n          amountYen\n        }\n      }\n      recordedAdjustments {\n        id\n        cancelledItemId\n        occurredAt\n        amountDeltaYen\n        reason\n      }\n      paymentAllocations {\n        paymentAccountId\n        amountYen\n        account {\n          id\n          name\n        }\n      }\n      items {\n        id\n        name\n        amountYen\n        remainingRefundableAmountYen\n        currency\n        quantity {\n          numerator\n          denominator\n          unit\n        }\n        printedUnitPrice {\n          amountYen\n          basis {\n            numerator\n            denominator\n            unit\n          }\n        }\n        effectiveUnitPrice {\n          numeratorYen\n          denominatorYen\n        }\n        revision\n        categoryId\n        productVariantId\n        memberAllocations {\n          memberId\n          weight\n          amountYen\n        }\n        allocations {\n          poolId\n          poolName\n          weight\n          amountYen\n        }\n        tags {\n          id\n          householdId\n          name\n          archived\n          revision\n        }\n      }\n      totalYen\n      correctionAmountYen\n      correctionCount\n      remainingRefundableAmountYen\n      revision\n      status\n      reviewStatus\n      createdAt\n      updatedAt\n    }\n    id\n  }\n}\n"
  }
};
})();

(node as any).hash = "31172145da61f63fbca38803851e13cd";

export default node;
