/**
 * @generated SignedSource<<d648c66ec59bb635c1fe993191546094>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type McpGrantScope = "READ" | "WRITE_DOCUMENT" | "WRITE_PENDING" | "%future added value";
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type SetMcpGrantInput = {
  clientId: string;
  householdId: string;
  scopes: ReadonlyArray<McpGrantScope>;
};
export type SetMcpGrantMutation$variables = {
  input: SetMcpGrantInput;
};
export type SetMcpGrantMutation$data = {
  readonly setMcpGrant: {
    readonly __typename: "McpGrantUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    readonly __typename: "SetMcpGrantSuccess";
    readonly grant: {
      readonly clientId: string;
      readonly id: string;
      readonly ownerMemberId: string;
      readonly scopes: ReadonlyArray<McpGrantScope>;
    };
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type SetMcpGrantMutation = {
  response: SetMcpGrantMutation$data;
  variables: SetMcpGrantMutation$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "input"
  }
],
v1 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "input",
        "variableName": "input"
      }
    ],
    "concreteType": null,
    "kind": "LinkedField",
    "name": "setMcpGrant",
    "plural": false,
    "selections": [
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "__typename",
        "storageKey": null
      },
      {
        "kind": "InlineFragment",
        "selections": [
          {
            "alias": null,
            "args": null,
            "concreteType": "McpGrantObject",
            "kind": "LinkedField",
            "name": "grant",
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
        ],
        "type": "SetMcpGrantSuccess",
        "abstractKey": null
      },
      {
        "kind": "InlineFragment",
        "selections": [
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "code",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "message",
            "storageKey": null
          }
        ],
        "type": "McpGrantUserError",
        "abstractKey": null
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
    "name": "SetMcpGrantMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "SetMcpGrantMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "a68b49c26b871417eb9e12e3625b9a02",
    "id": null,
    "metadata": {},
    "name": "SetMcpGrantMutation",
    "operationKind": "mutation",
    "text": "mutation SetMcpGrantMutation(\n  $input: SetMcpGrantInput!\n) {\n  setMcpGrant(input: $input) {\n    __typename\n    ... on SetMcpGrantSuccess {\n      grant {\n        id\n        ownerMemberId\n        clientId\n        scopes\n      }\n    }\n    ... on McpGrantUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "7c6bea57561c84cc57ee0fe6aa01a32f";

export default node;
