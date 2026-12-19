/**
 * @generated SignedSource<<d8da3af6663d2bbdb46fff142d079975>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type SettlementActivityKind = "GIFT" | "LOAN" | "REPAYMENT" | "SETTLEMENT_TRANSFER" | "SHARED_DEPOSIT" | "%future added value";
export type SettlementActivityState = "ACTIVE" | "CANCELLED" | "%future added value";
export type SettlementActivityQuery$variables = {
  after?: string | null | undefined;
  first?: number | null | undefined;
  householdId: string;
  kinds?: ReadonlyArray<SettlementActivityKind> | null | undefined;
};
export type SettlementActivityQuery$data = {
  readonly settlementActivity: {
    readonly edges: ReadonlyArray<{
      readonly node: {
        readonly affectsSettlement: boolean;
        readonly amountYen: number;
        readonly description: string | null | undefined;
        readonly editable: boolean;
        readonly fromMemberId: string;
        readonly fromMemberName: string;
        readonly id: string;
        readonly kind: SettlementActivityKind;
        readonly occurredAt: string;
        readonly recordId: string;
        readonly revision: number;
        readonly state: SettlementActivityState;
        readonly toMemberId: string | null | undefined;
        readonly toMemberName: string | null | undefined;
      };
    }>;
    readonly pageInfo: {
      readonly endCursor: string | null | undefined;
      readonly hasNextPage: boolean;
    };
  };
};
export type SettlementActivityQuery = {
  response: SettlementActivityQuery$data;
  variables: SettlementActivityQuery$variables;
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
  "name": "first"
},
v2 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "householdId"
},
v3 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "kinds"
},
v4 = [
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
        "name": "first",
        "variableName": "first"
      },
      {
        "kind": "Variable",
        "name": "householdId",
        "variableName": "householdId"
      },
      {
        "kind": "Variable",
        "name": "kinds",
        "variableName": "kinds"
      }
    ],
    "concreteType": "SettlementActivityConnection",
    "kind": "LinkedField",
    "name": "settlementActivity",
    "plural": false,
    "selections": [
      {
        "alias": null,
        "args": null,
        "concreteType": "SettlementActivityEdge",
        "kind": "LinkedField",
        "name": "edges",
        "plural": true,
        "selections": [
          {
            "alias": null,
            "args": null,
            "concreteType": "SettlementActivity",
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
                "name": "recordId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "revision",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "editable",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "fromMemberId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "toMemberId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "kind",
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
                "name": "amountYen",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "fromMemberName",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "toMemberName",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "description",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "state",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "affectsSettlement",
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
      (v2/*:: as any*/),
      (v3/*:: as any*/)
    ],
    "kind": "Fragment",
    "metadata": null,
    "name": "SettlementActivityQuery",
    "selections": (v4/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": [
      (v2/*:: as any*/),
      (v1/*:: as any*/),
      (v0/*:: as any*/),
      (v3/*:: as any*/)
    ],
    "kind": "Operation",
    "name": "SettlementActivityQuery",
    "selections": (v4/*:: as any*/)
  },
  "params": {
    "cacheID": "38e4c8e984145ebfc18505618f0ce055",
    "id": null,
    "metadata": {},
    "name": "SettlementActivityQuery",
    "operationKind": "query",
    "text": "query SettlementActivityQuery(\n  $householdId: ID!\n  $first: Int\n  $after: String\n  $kinds: [SettlementActivityKind!]\n) {\n  settlementActivity(householdId: $householdId, first: $first, after: $after, kinds: $kinds) {\n    edges {\n      node {\n        id\n        recordId\n        revision\n        editable\n        fromMemberId\n        toMemberId\n        kind\n        occurredAt\n        amountYen\n        fromMemberName\n        toMemberName\n        description\n        state\n        affectsSettlement\n      }\n    }\n    pageInfo {\n      endCursor\n      hasNextPage\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "afa4fb2c40263640cee13be61cde030e";

export default node;
