/**
 * @generated SignedSource<<787e0e44e5bc3eb97e4bb416a2490c3b>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type HomeDashboardQuery$variables = {
  from: string;
  householdId: string;
  period: string;
  to: string;
};
export type HomeDashboardQuery$data = {
  readonly monthlyCategorySpending: ReadonlyArray<{
    readonly amountYen: number;
    readonly period: string;
  }>;
  readonly pendingPurchases: {
    readonly totalCount: number;
  };
  readonly settlement: {
    readonly __typename: string;
    readonly lines: ReadonlyArray<{
      readonly amountDueYen: number;
    }>;
  };
};
export type HomeDashboardQuery = {
  response: HomeDashboardQuery$data;
  variables: HomeDashboardQuery$variables;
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
  "name": "period"
},
v3 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "to"
},
v4 = {
  "kind": "Variable",
  "name": "householdId",
  "variableName": "householdId"
},
v5 = {
  "alias": "pendingPurchases",
  "args": [
    {
      "fields": [
        (v4/*:: as any*/),
        {
          "kind": "Literal",
          "name": "reviewStatus",
          "value": "PENDING"
        }
      ],
      "kind": "ObjectValue",
      "name": "filter"
    },
    {
      "kind": "Literal",
      "name": "first",
      "value": 1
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
      "kind": "ScalarField",
      "name": "totalCount",
      "storageKey": null
    }
  ],
  "storageKey": null
},
v6 = {
  "alias": null,
  "args": [
    {
      "kind": "Variable",
      "name": "from",
      "variableName": "from"
    },
    (v4/*:: as any*/),
    {
      "kind": "Variable",
      "name": "to",
      "variableName": "to"
    }
  ],
  "concreteType": "MonthlyCategorySpending",
  "kind": "LinkedField",
  "name": "monthlyCategorySpending",
  "plural": true,
  "selections": [
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "period",
      "storageKey": null
    },
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "amountYen",
      "storageKey": null
    }
  ],
  "storageKey": null
},
v7 = [
  (v4/*:: as any*/),
  {
    "kind": "Variable",
    "name": "period",
    "variableName": "period"
  }
],
v8 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "__typename",
  "storageKey": null
},
v9 = {
  "alias": null,
  "args": null,
  "concreteType": "SettlementLine",
  "kind": "LinkedField",
  "name": "lines",
  "plural": true,
  "selections": [
    {
      "alias": null,
      "args": null,
      "kind": "ScalarField",
      "name": "amountDueYen",
      "storageKey": null
    }
  ],
  "storageKey": null
};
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
    "name": "HomeDashboardQuery",
    "selections": [
      (v5/*:: as any*/),
      (v6/*:: as any*/),
      {
        "alias": null,
        "args": (v7/*:: as any*/),
        "concreteType": null,
        "kind": "LinkedField",
        "name": "settlement",
        "plural": false,
        "selections": [
          (v8/*:: as any*/),
          (v9/*:: as any*/)
        ],
        "storageKey": null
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
    "name": "HomeDashboardQuery",
    "selections": [
      (v5/*:: as any*/),
      (v6/*:: as any*/),
      {
        "alias": null,
        "args": (v7/*:: as any*/),
        "concreteType": null,
        "kind": "LinkedField",
        "name": "settlement",
        "plural": false,
        "selections": [
          (v8/*:: as any*/),
          (v9/*:: as any*/),
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "id",
            "storageKey": null
          }
        ],
        "storageKey": null
      }
    ]
  },
  "params": {
    "cacheID": "7aa643ee0bcc2ae78220e7b81dc4a54d",
    "id": null,
    "metadata": {},
    "name": "HomeDashboardQuery",
    "operationKind": "query",
    "text": "query HomeDashboardQuery(\n  $householdId: ID!\n  $from: YearMonth!\n  $to: YearMonth!\n  $period: YearMonth!\n) {\n  pendingPurchases: purchases(filter: {householdId: $householdId, reviewStatus: PENDING}, first: 1) {\n    totalCount\n  }\n  monthlyCategorySpending(householdId: $householdId, from: $from, to: $to) {\n    period\n    amountYen\n  }\n  settlement(householdId: $householdId, period: $period) {\n    __typename\n    lines {\n      amountDueYen\n    }\n    id\n  }\n}\n"
  }
};
})();

(node as any).hash = "c3226489721272c83d9d433d31d87ae9";

export default node;
