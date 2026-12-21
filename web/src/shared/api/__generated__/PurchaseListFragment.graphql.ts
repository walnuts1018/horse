/**
 * @generated SignedSource<<434e84ad83efd4615f001c60f26315c0>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ReaderFragment } from 'relay-runtime';
export type PurchaseDatePrecision = "DATE_ONLY" | "DATE_TIME" | "%future added value";
export type PurchaseOrigin = "AI" | "MANUAL" | "UNKNOWN" | "%future added value";
export type PurchasePayerKind = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type PurchaseStatus = "CLOSED" | "DRAFT" | "POSTED" | "%future added value";
export type ReviewPurchaseStatus = "CONFIRMED" | "DELETED" | "PENDING" | "REJECTED" | "%future added value";
export type SourceKind = "BANK" | "CARD" | "EMAIL" | "ORDER" | "RECEIPT" | "%future added value";
import type { FragmentRefs } from "relay-runtime";
export type PurchaseListFragment$data = {
  readonly purchases: {
    readonly edges: ReadonlyArray<{
      readonly cursor: string;
      readonly matchingItems?: ReadonlyArray<{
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
      }> | null | undefined;
      readonly node: {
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
        readonly items?: ReadonlyArray<{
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
      };
    }>;
    readonly pageInfo: {
      readonly endCursor: string | null | undefined;
      readonly hasNextPage: boolean;
      readonly hasPreviousPage: boolean;
      readonly startCursor: string | null | undefined;
    };
    readonly syncCursor: string;
    readonly totalCount: number;
    readonly totalItemCount?: number | null | undefined;
  };
  readonly " $fragmentType": "PurchaseListFragment";
};
export type PurchaseListFragment$key = {
  readonly " $data"?: PurchaseListFragment$data;
  readonly " $fragmentSpreads": FragmentRefs<"PurchaseListFragment">;
};

import PurchasePaginationQuery_graphql from './PurchasePaginationQuery.graphql';

const node: ReaderFragment = (function(){
var v0 = [
  "purchases"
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
  "name": "householdId",
  "storageKey": null
},
v3 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "occurredAt",
  "storageKey": null
},
v4 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "memberId",
  "storageKey": null
},
v5 = {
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
    (v4/*:: as any*/)
  ],
  "storageKey": null
},
v6 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "totalYen",
  "storageKey": null
},
v7 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "amountYen",
  "storageKey": null
},
v8 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "name",
  "storageKey": null
},
v9 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "remainingRefundableAmountYen",
  "storageKey": null
},
v10 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "revision",
  "storageKey": null
},
v11 = [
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
v12 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "weight",
  "storageKey": null
},
v13 = [
  (v1/*:: as any*/),
  (v8/*:: as any*/),
  (v7/*:: as any*/),
  (v9/*:: as any*/),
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
    "selections": (v11/*:: as any*/),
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
      (v7/*:: as any*/),
      {
        "alias": null,
        "args": null,
        "concreteType": "PurchaseQuantity",
        "kind": "LinkedField",
        "name": "basis",
        "plural": false,
        "selections": (v11/*:: as any*/),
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
  (v10/*:: as any*/),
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
      (v4/*:: as any*/),
      (v12/*:: as any*/),
      (v7/*:: as any*/)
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
      (v12/*:: as any*/),
      (v7/*:: as any*/)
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
      (v2/*:: as any*/),
      (v8/*:: as any*/),
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "archived",
        "storageKey": null
      },
      (v10/*:: as any*/)
    ],
    "storageKey": null
  }
];
return {
  "argumentDefinitions": [
    {
      "defaultValue": null,
      "kind": "LocalArgument",
      "name": "after"
    },
    {
      "defaultValue": null,
      "kind": "LocalArgument",
      "name": "filter"
    },
    {
      "defaultValue": 100,
      "kind": "LocalArgument",
      "name": "first"
    },
    {
      "defaultValue": false,
      "kind": "LocalArgument",
      "name": "itemMode"
    }
  ],
  "kind": "Fragment",
  "metadata": {
    "connection": [
      {
        "count": "first",
        "cursor": "after",
        "direction": "forward",
        "path": (v0/*:: as any*/)
      }
    ],
    "refetch": {
      "connection": {
        "forward": {
          "count": "first",
          "cursor": "after"
        },
        "backward": null,
        "path": (v0/*:: as any*/)
      },
      "fragmentPathInResult": [],
      "operation": PurchasePaginationQuery_graphql
    }
  },
  "name": "PurchaseListFragment",
  "selections": [
    {
      "alias": "purchases",
      "args": [
        {
          "kind": "Variable",
          "name": "filter",
          "variableName": "filter"
        }
      ],
      "concreteType": "PurchaseConnection",
      "kind": "LinkedField",
      "name": "__PurchaseListFragment_purchases_connection",
      "plural": false,
      "selections": [
        {
          "alias": null,
          "args": null,
          "concreteType": "PurchaseEdge",
          "kind": "LinkedField",
          "name": "edges",
          "plural": true,
          "selections": [
            {
              "alias": null,
              "args": null,
              "kind": "ScalarField",
              "name": "cursor",
              "storageKey": null
            },
            {
              "alias": null,
              "args": null,
              "concreteType": "Purchase",
              "kind": "LinkedField",
              "name": "node",
              "plural": false,
              "selections": [
                (v1/*:: as any*/),
                (v2/*:: as any*/),
                (v3/*:: as any*/),
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "datePrecision",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "merchant",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "origin",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "hasEvidence",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "sourceKinds",
                  "storageKey": null
                },
                (v5/*:: as any*/),
                {
                  "alias": null,
                  "args": null,
                  "concreteType": "EffectivePurchaseSettlement",
                  "kind": "LinkedField",
                  "name": "effectiveSettlement",
                  "plural": false,
                  "selections": [
                    (v5/*:: as any*/),
                    (v6/*:: as any*/),
                    {
                      "alias": null,
                      "args": null,
                      "concreteType": "EffectivePurchaseMemberAmount",
                      "kind": "LinkedField",
                      "name": "memberAmounts",
                      "plural": true,
                      "selections": [
                        (v4/*:: as any*/),
                        (v7/*:: as any*/)
                      ],
                      "storageKey": null
                    }
                  ],
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "concreteType": "RecordedPurchaseAdjustment",
                  "kind": "LinkedField",
                  "name": "recordedAdjustments",
                  "plural": true,
                  "selections": [
                    (v1/*:: as any*/),
                    {
                      "alias": null,
                      "args": null,
                      "kind": "ScalarField",
                      "name": "cancelledItemId",
                      "storageKey": null
                    },
                    (v3/*:: as any*/),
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
                {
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
                    (v7/*:: as any*/),
                    {
                      "alias": null,
                      "args": null,
                      "concreteType": "Account",
                      "kind": "LinkedField",
                      "name": "account",
                      "plural": false,
                      "selections": [
                        (v1/*:: as any*/),
                        (v8/*:: as any*/)
                      ],
                      "storageKey": null
                    }
                  ],
                  "storageKey": null
                },
                (v6/*:: as any*/),
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "correctionAmountYen",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "correctionCount",
                  "storageKey": null
                },
                (v9/*:: as any*/),
                (v10/*:: as any*/),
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
                  "kind": "ScalarField",
                  "name": "reviewStatus",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "createdAt",
                  "storageKey": null
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "updatedAt",
                  "storageKey": null
                },
                {
                  "condition": "itemMode",
                  "kind": "Condition",
                  "passingValue": false,
                  "selections": [
                    {
                      "alias": null,
                      "args": null,
                      "concreteType": "PurchaseItem",
                      "kind": "LinkedField",
                      "name": "items",
                      "plural": true,
                      "selections": (v13/*:: as any*/),
                      "storageKey": null
                    }
                  ]
                },
                {
                  "alias": null,
                  "args": null,
                  "kind": "ScalarField",
                  "name": "__typename",
                  "storageKey": null
                }
              ],
              "storageKey": null
            },
            {
              "condition": "itemMode",
              "kind": "Condition",
              "passingValue": true,
              "selections": [
                {
                  "alias": null,
                  "args": null,
                  "concreteType": "PurchaseItem",
                  "kind": "LinkedField",
                  "name": "matchingItems",
                  "plural": true,
                  "selections": (v13/*:: as any*/),
                  "storageKey": null
                }
              ]
            }
          ],
          "storageKey": null
        },
        {
          "alias": null,
          "args": null,
          "concreteType": "PageInfo",
          "kind": "LinkedField",
          "name": "pageInfo",
          "plural": false,
          "selections": [
            {
              "alias": null,
              "args": null,
              "kind": "ScalarField",
              "name": "startCursor",
              "storageKey": null
            },
            {
              "alias": null,
              "args": null,
              "kind": "ScalarField",
              "name": "endCursor",
              "storageKey": null
            },
            {
              "alias": null,
              "args": null,
              "kind": "ScalarField",
              "name": "hasNextPage",
              "storageKey": null
            },
            {
              "alias": null,
              "args": null,
              "kind": "ScalarField",
              "name": "hasPreviousPage",
              "storageKey": null
            }
          ],
          "storageKey": null
        },
        {
          "alias": null,
          "args": null,
          "kind": "ScalarField",
          "name": "totalCount",
          "storageKey": null
        },
        {
          "condition": "itemMode",
          "kind": "Condition",
          "passingValue": true,
          "selections": [
            {
              "alias": null,
              "args": null,
              "kind": "ScalarField",
              "name": "totalItemCount",
              "storageKey": null
            }
          ]
        },
        {
          "alias": null,
          "args": null,
          "kind": "ScalarField",
          "name": "syncCursor",
          "storageKey": null
        }
      ],
      "storageKey": null
    }
  ],
  "type": "Query",
  "abstractKey": null
};
})();

(node as any).hash = "8650e367f05d328e6d052fcc7b15de7f";

export default node;
