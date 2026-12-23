/**
 * @generated SignedSource<<4af93def887e807b95742d8a76e4cb27>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
import type { FragmentRefs } from "relay-runtime";
export type PurchaseAmountTarget = "EFFECTIVE_PURCHASE" | "ITEM" | "PURCHASE" | "%future added value";
export type PurchaseOrigin = "AI" | "MANUAL" | "UNKNOWN" | "%future added value";
export type PurchasePayerKind = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type PurchasePendingReason = "MISSING_ALLOCATION" | "NEEDS_REVIEW" | "UNKNOWN_PAYER" | "%future added value";
export type PurchaseSpendingScope = "CONFIRMED" | "INCLUDING_PENDING" | "%future added value";
export type PurchaseStatus = "CLOSED" | "DRAFT" | "POSTED" | "%future added value";
export type ReviewPurchaseStatus = "CONFIRMED" | "DELETED" | "PENDING" | "REJECTED" | "%future added value";
export type SourceKind = "BANK" | "CARD" | "EMAIL" | "ORDER" | "RECEIPT" | "%future added value";
export type PurchaseFilter = {
  allocationMemberId?: string | null | undefined;
  amountTarget?: PurchaseAmountTarget | null | undefined;
  categoryId?: string | null | undefined;
  from?: string | null | undefined;
  hasEvidence?: boolean | null | undefined;
  highestAmountFirst?: boolean | null | undefined;
  householdId: string;
  maximumAmount?: number | null | undefined;
  minimumAmount?: number | null | undefined;
  origin?: PurchaseOrigin | null | undefined;
  ownConfirmedManual?: boolean | null | undefined;
  payerKind?: PurchasePayerKind | null | undefined;
  payerMemberId?: string | null | undefined;
  paymentAccountId?: string | null | undefined;
  pendingReason?: PurchasePendingReason | null | undefined;
  poolId?: string | null | undefined;
  reportingMerchant?: string | null | undefined;
  reviewStatus?: ReviewPurchaseStatus | null | undefined;
  search?: string | null | undefined;
  sourceKind?: SourceKind | null | undefined;
  spendingScope?: PurchaseSpendingScope | null | undefined;
  status?: PurchaseStatus | null | undefined;
  tagId?: string | null | undefined;
  to?: string | null | undefined;
  uncategorized?: boolean | null | undefined;
};
export type AnalysisEvidenceQuery$variables = {
  from: string;
  householdId: string;
  purchaseFilter: PurchaseFilter;
  to: string;
};
export type AnalysisEvidenceQuery$data = {
  readonly " $fragmentSpreads": FragmentRefs<"AnalysisUnbackedPurchasesFragment" | "AnalysisUndatedUnmatchedObservationsFragment" | "AnalysisUnmatchedObservationsFragment">;
};
export type AnalysisEvidenceQuery = {
  response: AnalysisEvidenceQuery$data;
  variables: AnalysisEvidenceQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "from"
},
v1 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "householdId"
},
v2 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "purchaseFilter"
},
v3 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "to"
},
v4 = {
  "kind": "Variable",
  "name": "filter",
  "variableName": "purchaseFilter"
},
v5 = {
  "kind": "Variable",
  "name": "from",
  "variableName": "from"
},
v6 = {
  "kind": "Variable",
  "name": "householdId",
  "variableName": "householdId"
},
v7 = {
  "kind": "Variable",
  "name": "to",
  "variableName": "to"
},
v8 = {
  "kind": "Literal",
  "name": "first",
  "value": 8
},
v9 = [
  (v4/*:: as any*/),
  (v8/*:: as any*/)
],
v10 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "id",
  "storageKey": null
},
v11 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "occurredAt",
  "storageKey": null
},
v12 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "merchant",
  "storageKey": null
},
v13 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "__typename",
  "storageKey": null
},
v14 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "cursor",
  "storageKey": null
},
v15 = {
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
      "name": "endCursor",
      "storageKey": null
    },
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "hasNextPage",
      "storageKey": null
    }
  ],
  "storageKey": null
},
v16 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "totalCount",
  "storageKey": null
},
v17 = [
  (v8/*:: as any*/),
  (v5/*:: as any*/),
  (v6/*:: as any*/),
  {
    "kind": "Literal",
    "name": "state",
    "value": "UNMATCHED"
  },
  (v7/*:: as any*/)
],
v18 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "sourceKind",
  "storageKey": null
},
v19 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "reportedAmountYen",
  "storageKey": null
},
v20 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "orderId",
  "storageKey": null
},
v21 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "transactionId",
  "storageKey": null
},
v22 = [
  (v8/*:: as any*/),
  (v6/*:: as any*/)
];
return {
  "fragment": {
    "argumentDefinitions": [
      (v0/*:: as any*/),
      (v1/*:: as any*/),
      (v2/*:: as any*/),
      (v3/*:: as any*/)
    ],
    "kind": "Fragment",
    "metadata": null,
    "name": "AnalysisEvidenceQuery",
    "selections": [
      {
        "args": [
          (v4/*:: as any*/)
        ],
        "kind": "FragmentSpread",
        "name": "AnalysisUnbackedPurchasesFragment"
      },
      {
        "args": [
          (v5/*:: as any*/),
          (v6/*:: as any*/),
          (v7/*:: as any*/)
        ],
        "kind": "FragmentSpread",
        "name": "AnalysisUnmatchedObservationsFragment"
      },
      {
        "args": [
          (v6/*:: as any*/)
        ],
        "kind": "FragmentSpread",
        "name": "AnalysisUndatedUnmatchedObservationsFragment"
      }
    ],
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": [
      (v1/*:: as any*/),
      (v0/*:: as any*/),
      (v3/*:: as any*/),
      (v2/*:: as any*/)
    ],
    "kind": "Operation",
    "name": "AnalysisEvidenceQuery",
    "selections": [
      {
        "alias": null,
        "args": (v9/*:: as any*/),
        "concreteType": "PurchaseConnection",
        "kind": "LinkedField",
        "name": "purchases",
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
                "concreteType": "Purchase",
                "kind": "LinkedField",
                "name": "node",
                "plural": false,
                "selections": [
                  (v10/*:: as any*/),
                  (v11/*:: as any*/),
                  (v12/*:: as any*/),
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "totalYen",
                    "storageKey": null
                  },
                  (v13/*:: as any*/)
                ],
                "storageKey": null
              },
              (v14/*:: as any*/)
            ],
            "storageKey": null
          },
          (v15/*:: as any*/),
          (v16/*:: as any*/)
        ],
        "storageKey": null
      },
      {
        "alias": null,
        "args": (v9/*:: as any*/),
        "filters": [
          "filter"
        ],
        "handle": "connection",
        "key": "AnalysisUnbackedPurchasesFragment_purchases",
        "kind": "LinkedHandle",
        "name": "purchases"
      },
      {
        "alias": null,
        "args": (v17/*:: as any*/),
        "concreteType": "UnmatchedObservationConnection",
        "kind": "LinkedField",
        "name": "unmatchedObservations",
        "plural": false,
        "selections": [
          {
            "alias": null,
            "args": null,
            "concreteType": "UnmatchedObservationEdge",
            "kind": "LinkedField",
            "name": "edges",
            "plural": true,
            "selections": [
              {
                "alias": null,
                "args": null,
                "concreteType": null,
                "kind": "LinkedField",
                "name": "node",
                "plural": false,
                "selections": [
                  (v13/*:: as any*/),
                  (v10/*:: as any*/),
                  {
                    "kind": "InlineFragment",
                    "selections": [
                      (v18/*:: as any*/),
                      (v12/*:: as any*/),
                      (v11/*:: as any*/),
                      {
                        "alias": null,
                        "args": null,
                        "kind": "ScalarField",
                        "name": "occurredOn",
                        "storageKey": null
                      },
                      (v19/*:: as any*/),
                      (v20/*:: as any*/),
                      (v21/*:: as any*/)
                    ],
                    "type": "UnmatchedObservation",
                    "abstractKey": null
                  }
                ],
                "storageKey": null
              },
              (v14/*:: as any*/)
            ],
            "storageKey": null
          },
          (v15/*:: as any*/),
          (v16/*:: as any*/)
        ],
        "storageKey": null
      },
      {
        "alias": null,
        "args": (v17/*:: as any*/),
        "filters": [
          "householdId",
          "from",
          "to"
        ],
        "handle": "connection",
        "key": "AnalysisUnmatchedObservationsFragment_unmatchedObservations",
        "kind": "LinkedHandle",
        "name": "unmatchedObservations"
      },
      {
        "alias": null,
        "args": (v22/*:: as any*/),
        "concreteType": "UnmatchedObservationConnection",
        "kind": "LinkedField",
        "name": "undatedUnmatchedObservations",
        "plural": false,
        "selections": [
          {
            "alias": null,
            "args": null,
            "concreteType": "UnmatchedObservationEdge",
            "kind": "LinkedField",
            "name": "edges",
            "plural": true,
            "selections": [
              {
                "alias": null,
                "args": null,
                "concreteType": null,
                "kind": "LinkedField",
                "name": "node",
                "plural": false,
                "selections": [
                  (v13/*:: as any*/),
                  (v10/*:: as any*/),
                  {
                    "kind": "InlineFragment",
                    "selections": [
                      (v18/*:: as any*/),
                      (v12/*:: as any*/),
                      (v19/*:: as any*/),
                      (v20/*:: as any*/),
                      (v21/*:: as any*/)
                    ],
                    "type": "UnmatchedObservation",
                    "abstractKey": null
                  }
                ],
                "storageKey": null
              },
              (v14/*:: as any*/)
            ],
            "storageKey": null
          },
          (v15/*:: as any*/),
          (v16/*:: as any*/)
        ],
        "storageKey": null
      },
      {
        "alias": null,
        "args": (v22/*:: as any*/),
        "filters": [
          "householdId"
        ],
        "handle": "connection",
        "key": "AnalysisUndatedUnmatchedObservationsFragment_undatedUnmatchedObservations",
        "kind": "LinkedHandle",
        "name": "undatedUnmatchedObservations"
      }
    ]
  },
  "params": {
    "cacheID": "788bef235a4d7f144193ecef36a54aa7",
    "id": null,
    "metadata": {},
    "name": "AnalysisEvidenceQuery",
    "operationKind": "query",
    "text": "query AnalysisEvidenceQuery(\n  $householdId: ID!\n  $from: YearMonth!\n  $to: YearMonth!\n  $purchaseFilter: PurchaseFilter!\n) {\n  ...AnalysisUnbackedPurchasesFragment_i4QhS\n  ...AnalysisUnmatchedObservationsFragment_2M8lQq\n  ...AnalysisUndatedUnmatchedObservationsFragment_2BD5SD\n}\n\nfragment AnalysisUnbackedPurchasesFragment_i4QhS on Query {\n  purchases(filter: $purchaseFilter, first: 8) {\n    edges {\n      node {\n        id\n        occurredAt\n        merchant\n        totalYen\n        __typename\n      }\n      cursor\n    }\n    pageInfo {\n      endCursor\n      hasNextPage\n    }\n    totalCount\n  }\n}\n\nfragment AnalysisUndatedUnmatchedObservationsFragment_2BD5SD on Query {\n  undatedUnmatchedObservations(householdId: $householdId, first: 8) {\n    edges {\n      node {\n        __typename\n        id\n        ... on UnmatchedObservation {\n          sourceKind\n          merchant\n          reportedAmountYen\n          orderId\n          transactionId\n        }\n      }\n      cursor\n    }\n    pageInfo {\n      endCursor\n      hasNextPage\n    }\n    totalCount\n  }\n}\n\nfragment AnalysisUnmatchedObservationsFragment_2M8lQq on Query {\n  unmatchedObservations(householdId: $householdId, from: $from, to: $to, state: UNMATCHED, first: 8) {\n    edges {\n      node {\n        __typename\n        id\n        ... on UnmatchedObservation {\n          sourceKind\n          merchant\n          occurredAt\n          occurredOn\n          reportedAmountYen\n          orderId\n          transactionId\n        }\n      }\n      cursor\n    }\n    pageInfo {\n      endCursor\n      hasNextPage\n    }\n    totalCount\n  }\n}\n"
  }
};
})();

(node as any).hash = "6e684206006dcc09afd9826122cfefea";

export default node;
