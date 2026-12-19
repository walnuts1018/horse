/**
 * @generated SignedSource<<9f54de22b2fc571a47b95fc72ae81a51>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type HomeDashboardQuery$variables = {
  from: string;
  householdId: string;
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
  "name": "to"
},
v3 = {
  "kind": "Variable",
  "name": "householdId",
  "variableName": "householdId"
},
v4 = [
  {
    "alias": "pendingPurchases",
    "args": [
      {
        "fields": [
          (v3/*:: as any*/),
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
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "from",
        "variableName": "from"
      },
      (v3/*:: as any*/),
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
    "name": "HomeDashboardQuery",
    "selections": (v4/*:: as any*/),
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
    "name": "HomeDashboardQuery",
    "selections": (v4/*:: as any*/)
  },
  "params": {
    "cacheID": "7dc7b01e8ba5566736c26784186ec5b8",
    "id": null,
    "metadata": {},
    "name": "HomeDashboardQuery",
    "operationKind": "query",
    "text": "query HomeDashboardQuery(\n  $householdId: ID!\n  $from: YearMonth!\n  $to: YearMonth!\n) {\n  pendingPurchases: purchases(filter: {householdId: $householdId, reviewStatus: PENDING}, first: 1) {\n    totalCount\n  }\n  monthlyCategorySpending(householdId: $householdId, from: $from, to: $to) {\n    period\n    amountYen\n  }\n}\n"
  }
};
})();

(node as any).hash = "56b6bb859f7751a9830b18f35b0d9f35";

export default node;
