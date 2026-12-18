/**
 * @generated SignedSource<<f453e4d3b30b89201e272456e3e4a0da>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type McpClientCandidatesQuery$variables = {
  householdId: string;
};
export type McpClientCandidatesQuery$data = {
  readonly mcpClientCandidates: ReadonlyArray<{
    readonly clientId: string;
    readonly lastSeenAt: string;
  }> | null | undefined;
};
export type McpClientCandidatesQuery = {
  response: McpClientCandidatesQuery$data;
  variables: McpClientCandidatesQuery$variables;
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
    "concreteType": "McpClientCandidate",
    "kind": "LinkedField",
    "name": "mcpClientCandidates",
    "plural": true,
    "selections": [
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
        "name": "lastSeenAt",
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
    "name": "McpClientCandidatesQuery",
    "selections": (v1/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "McpClientCandidatesQuery",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "78c1a1f31c7c0b93c4eedaf615e14cc5",
    "id": null,
    "metadata": {},
    "name": "McpClientCandidatesQuery",
    "operationKind": "query",
    "text": "query McpClientCandidatesQuery(\n  $householdId: ID!\n) {\n  mcpClientCandidates(householdId: $householdId) {\n    clientId\n    lastSeenAt\n  }\n}\n"
  }
};
})();

(node as any).hash = "b035376b748c5c150ce0add61c588b87";

export default node;
