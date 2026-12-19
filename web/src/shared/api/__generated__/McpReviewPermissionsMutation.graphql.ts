/**
 * @generated SignedSource<<42741f12dc26803a4fc98a9cbc168c12>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type McpReviewPermissionsMutation$variables = {
  enabled: boolean;
  householdId: string;
  memberId: string;
};
export type McpReviewPermissionsMutation$data = {
  readonly setMcpPurchaseReviewPermission: boolean;
};
export type McpReviewPermissionsMutation = {
  response: McpReviewPermissionsMutation$data;
  variables: McpReviewPermissionsMutation$variables;
};

const node: ConcreteRequest = (function(){
var v0 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "enabled"
},
v1 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "householdId"
},
v2 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "memberId"
},
v3 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "enabled",
        "variableName": "enabled"
      },
      {
        "kind": "Variable",
        "name": "householdId",
        "variableName": "householdId"
      },
      {
        "kind": "Variable",
        "name": "memberId",
        "variableName": "memberId"
      }
    ],
    "kind": "ScalarField",
    "name": "setMcpPurchaseReviewPermission",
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
    "name": "McpReviewPermissionsMutation",
    "selections": (v3/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": [
      (v1/*:: as any*/),
      (v2/*:: as any*/),
      (v0/*:: as any*/)
    ],
    "kind": "Operation",
    "name": "McpReviewPermissionsMutation",
    "selections": (v3/*:: as any*/)
  },
  "params": {
    "cacheID": "f036febcdc0e5ca9487b1e38081413fc",
    "id": null,
    "metadata": {},
    "name": "McpReviewPermissionsMutation",
    "operationKind": "mutation",
    "text": "mutation McpReviewPermissionsMutation(\n  $householdId: ID!\n  $memberId: ID!\n  $enabled: Boolean!\n) {\n  setMcpPurchaseReviewPermission(householdId: $householdId, memberId: $memberId, enabled: $enabled)\n}\n"
  }
};
})();

(node as any).hash = "ea6b5004b09899a5c08829e5ffe6ab82";

export default node;
