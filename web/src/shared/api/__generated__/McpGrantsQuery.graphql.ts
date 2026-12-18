/**
 * @generated SignedSource<<d61f145aa2bc92bff00feadc0cf8f591>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type McpGrantScope = "READ" | "WRITE_DOCUMENT" | "WRITE_PENDING" | "%future added value";
export type McpGrantsQuery$variables = {
  householdId: string;
};
export type McpGrantsQuery$data = {
  readonly mcpGrants: ReadonlyArray<{
    readonly clientId: string;
    readonly id: string;
    readonly ownerMemberId: string;
    readonly scopes: ReadonlyArray<McpGrantScope>;
  }> | null | undefined;
};
export type McpGrantsQuery = {
  response: McpGrantsQuery$data;
  variables: McpGrantsQuery$variables;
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
    "concreteType": "McpGrantObject",
    "kind": "LinkedField",
    "name": "mcpGrants",
    "plural": true,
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
        "name": "ownerMemberId",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "clientId",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "scopes",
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
    "name": "McpGrantsQuery",
    "selections": (v1/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "McpGrantsQuery",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "d38b92054b5b6d01abf771ac6fff43b4",
    "id": null,
    "metadata": {},
    "name": "McpGrantsQuery",
    "operationKind": "query",
    "text": "query McpGrantsQuery(\n  $householdId: ID!\n) {\n  mcpGrants(householdId: $householdId) {\n    id\n    ownerMemberId\n    clientId\n    scopes\n  }\n}\n"
  }
};
})();

(node as any).hash = "a1b22ea5110ba6cc1cf62d7a08171f95";

export default node;
