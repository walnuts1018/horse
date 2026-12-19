/**
 * @generated SignedSource<<c663e183d0e16ee24a9abd965e69e969>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type SpendingAnalysisQuery$variables = {
  from: string;
  householdId: string;
  includePending: boolean;
  to: string;
};
export type SpendingAnalysisQuery$data = {
  readonly monthlyCategorySpending: ReadonlyArray<{
    readonly amountYen: number;
    readonly categoryId: string | null | undefined;
    readonly categoryName: string | null | undefined;
    readonly expenseYen: number;
    readonly period: string;
    readonly refundYen: number;
  }>;
  readonly monthlySpendingCoverage?: ReadonlyArray<{
    readonly pendingWithoutItemsCount: number;
    readonly period: string;
  }>;
};
export type SpendingAnalysisQuery = {
  response: SpendingAnalysisQuery$data;
  variables: SpendingAnalysisQuery$variables;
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
  "name": "includePending"
},
v3 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "to"
},
v4 = {
  "kind": "Variable",
  "name": "from",
  "variableName": "from"
},
v5 = {
  "kind": "Variable",
  "name": "householdId",
  "variableName": "householdId"
},
v6 = {
  "kind": "Variable",
  "name": "to",
  "variableName": "to"
},
v7 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "period",
  "storageKey": null
},
v8 = [
  {
    "alias": null,
    "args": [
      (v4/*:: as any*/),
      (v5/*:: as any*/),
      {
        "kind": "Variable",
        "name": "includePending",
        "variableName": "includePending"
      },
      (v6/*:: as any*/)
    ],
    "concreteType": "MonthlyCategorySpending",
    "kind": "LinkedField",
    "name": "monthlyCategorySpending",
    "plural": true,
    "selections": [
      (v7/*:: as any*/),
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
        "name": "categoryName",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "amountYen",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "expenseYen",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "refundYen",
        "storageKey": null
      }
    ],
    "storageKey": null
  },
  {
    "condition": "includePending",
    "kind": "Condition",
    "passingValue": true,
    "selections": [
      {
        "alias": null,
        "args": [
          (v4/*:: as any*/),
          (v5/*:: as any*/),
          (v6/*:: as any*/)
        ],
        "concreteType": "MonthlySpendingCoverage",
        "kind": "LinkedField",
        "name": "monthlySpendingCoverage",
        "plural": true,
        "selections": [
          (v7/*:: as any*/),
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "pendingWithoutItemsCount",
            "storageKey": null
          }
        ],
        "storageKey": null
      }
    ]
  }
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
    "name": "SpendingAnalysisQuery",
    "selections": (v8/*:: as any*/),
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
    "name": "SpendingAnalysisQuery",
    "selections": (v8/*:: as any*/)
  },
  "params": {
    "cacheID": "008972c993d73918e64b10204153d411",
    "id": null,
    "metadata": {},
    "name": "SpendingAnalysisQuery",
    "operationKind": "query",
    "text": "query SpendingAnalysisQuery(\n  $householdId: ID!\n  $from: YearMonth!\n  $to: YearMonth!\n  $includePending: Boolean!\n) {\n  monthlyCategorySpending(householdId: $householdId, from: $from, to: $to, includePending: $includePending) {\n    period\n    categoryId\n    categoryName\n    amountYen\n    expenseYen\n    refundYen\n  }\n  monthlySpendingCoverage(householdId: $householdId, from: $from, to: $to) @include(if: $includePending) {\n    period\n    pendingWithoutItemsCount\n  }\n}\n"
  }
};
})();

(node as any).hash = "97b632e46ba5159b29ab12a523894db8";

export default node;
