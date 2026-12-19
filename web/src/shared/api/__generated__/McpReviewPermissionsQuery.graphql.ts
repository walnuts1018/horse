/**
 * @generated SignedSource<<ee661dc21806f52a9f4d6e27bb14eb5b>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type McpReviewPermissionsQuery$variables = {
  householdId: string;
};
export type McpReviewPermissionsQuery$data = {
  readonly mcpPurchaseReviewPermissions: ReadonlyArray<string>;
};
export type McpReviewPermissionsQuery = {
  response: McpReviewPermissionsQuery$data;
  variables: McpReviewPermissionsQuery$variables;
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
    "kind": "ScalarField",
    "name": "mcpPurchaseReviewPermissions",
    "storageKey": null
  }
];
return {
  "fragment": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Fragment",
    "metadata": null,
    "name": "McpReviewPermissionsQuery",
    "selections": (v1/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "McpReviewPermissionsQuery",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "722b1e24c7c6e17b2e7e4e50d1af13fd",
    "id": null,
    "metadata": {},
    "name": "McpReviewPermissionsQuery",
    "operationKind": "query",
    "text": "query McpReviewPermissionsQuery(\n  $householdId: ID!\n) {\n  mcpPurchaseReviewPermissions(householdId: $householdId)\n}\n"
  }
};
})();

(node as any).hash = "3bc381d8e5c5159b540486b0a4340f08";

export default node;
