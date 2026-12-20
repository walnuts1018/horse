/**
 * @generated SignedSource<<df8aad22da8a45500d876e77e455b6bf>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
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
export type RecurringExpenseMatchCandidatesQuery$variables = {
  after?: string | null | undefined;
  filter: PurchaseFilter;
  first?: number | null | undefined;
};
export type RecurringExpenseMatchCandidatesQuery$data = {
  readonly purchases: {
    readonly edges: ReadonlyArray<{
      readonly node: {
        readonly id: string;
        readonly merchant: string;
        readonly occurredAt: string;
        readonly status: PurchaseStatus;
        readonly totalYen: number;
      };
    }>;
    readonly pageInfo: {
      readonly endCursor: string | null | undefined;
      readonly hasNextPage: boolean;
    };
  };
};
export type RecurringExpenseMatchCandidatesQuery = {
  response: RecurringExpenseMatchCandidatesQuery$data;
  variables: RecurringExpenseMatchCandidatesQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "after"
},
v1 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "filter"
},
v2 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "first"
},
v3 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "after",
        "variableName": "after"
      },
      {
        "kind": "Variable",
        "name": "filter",
        "variableName": "filter"
      },
      {
        "kind": "Variable",
        "name": "first",
        "variableName": "first"
      }
    ],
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
                "name": "occurredAt",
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
                "name": "totalYen",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "status",
                "storageKey": null
              }
            ],
            "storageKey": null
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
            "name": "hasNextPage",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "endCursor",
            "storageKey": null
          }
        ],
        "storageKey": null
      }
    ],
    "storageKey": null
  }
];
return {
  "fragment": {
    "argumentDefinitions": [
      (v0/*:: as any*/),
      (v1/*:: as any*/),
      (v2/*:: as any*/)
    ],
    "kind": "Fragment",
    "metadata": null,
    "name": "RecurringExpenseMatchCandidatesQuery",
    "selections": (v3/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": [
      (v1/*:: as any*/),
      (v0/*:: as any*/),
      (v2/*:: as any*/)
    ],
    "kind": "Operation",
    "name": "RecurringExpenseMatchCandidatesQuery",
    "selections": (v3/*:: as any*/)
  },
  "params": {
    "cacheID": "d321add5c7899351ece0e3526bd6f7a9",
    "id": null,
    "metadata": {},
    "name": "RecurringExpenseMatchCandidatesQuery",
    "operationKind": "query",
    "text": "query RecurringExpenseMatchCandidatesQuery(\n  $filter: PurchaseFilter!\n  $after: String\n  $first: Int\n) {\n  purchases(filter: $filter, after: $after, first: $first) {\n    edges {\n      node {\n        id\n        occurredAt\n        merchant\n        totalYen\n        status\n      }\n    }\n    pageInfo {\n      hasNextPage\n      endCursor\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "7df71075e25a1a6ded21f7d67f768475";

export default node;
