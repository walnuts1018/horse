/**
 * @generated SignedSource<<08110b10166b7b208a80b336b1fa3ea4>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MemberAllocationHistoryQuery$variables = {
  householdId: string;
};
export type MemberAllocationHistoryQuery$data = {
  readonly memberAllocationHistory: ReadonlyArray<{
    readonly allocations: ReadonlyArray<{
      readonly memberId: string;
      readonly memberName: string;
      readonly weight: number;
    }>;
    readonly effectiveFrom: string;
    readonly version: number;
  }>;
};
export type MemberAllocationHistoryQuery = {
  response: MemberAllocationHistoryQuery$data;
  variables: MemberAllocationHistoryQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "householdId"
  }
],
v1 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "householdId",
        "variableName": "householdId"
      }
    ],
    "concreteType": "MemberAllocationRevision",
    "kind": "LinkedField",
    "name": "memberAllocationHistory",
    "plural": true,
    "selections": [
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "effectiveFrom",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "version",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "concreteType": "MemberAllocationHistoryEntry",
        "kind": "LinkedField",
        "name": "allocations",
        "plural": true,
        "selections": [
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "memberId",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "memberName",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "weight",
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
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Fragment",
    "metadata": null,
    "name": "MemberAllocationHistoryQuery",
    "selections": (v1/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "MemberAllocationHistoryQuery",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "6222c0730f1a6d137e5c5e4a6af300e7",
    "id": null,
    "metadata": {},
    "name": "MemberAllocationHistoryQuery",
    "operationKind": "query",
    "text": "query MemberAllocationHistoryQuery(\n  $householdId: ID!\n) {\n  memberAllocationHistory(householdId: $householdId) {\n    effectiveFrom\n    version\n    allocations {\n      memberId\n      memberName\n      weight\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "6ef5c16d236ef0d31765e061e394bdc6";

export default node;
