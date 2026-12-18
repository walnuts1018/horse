/**
 * @generated SignedSource<<5c94be05156b4905d248811a06c560e9>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type RevokeMcpGrantInput = {
  grantId: string;
  householdId: string;
};
export type RevokeMcpGrantMutation$variables = {
  input: RevokeMcpGrantInput;
};
export type RevokeMcpGrantMutation$data = {
  readonly revokeMcpGrant: {
    readonly __typename: "McpGrantUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    readonly __typename: "RevokeMcpGrantSuccess";
    readonly grantId: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type RevokeMcpGrantMutation = {
  response: RevokeMcpGrantMutation$data;
  variables: RevokeMcpGrantMutation$variables;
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
    "name": "revokeMcpGrant",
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
            "kind": "ScalarField",
            "name": "grantId",
            "storageKey": null
          }
        ],
        "type": "RevokeMcpGrantSuccess",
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
    "name": "RevokeMcpGrantMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "RevokeMcpGrantMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "21cead85317d5598824e19f4dc54ecf2",
    "id": null,
    "metadata": {},
    "name": "RevokeMcpGrantMutation",
    "operationKind": "mutation",
    "text": "mutation RevokeMcpGrantMutation(\n  $input: RevokeMcpGrantInput!\n) {\n  revokeMcpGrant(input: $input) {\n    __typename\n    ... on RevokeMcpGrantSuccess {\n      grantId\n    }\n    ... on McpGrantUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "e3b150eb9bb12842655b36f5cfb73395";

export default node;
