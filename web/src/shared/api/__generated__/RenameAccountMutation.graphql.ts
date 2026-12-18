/**
 * @generated SignedSource<<84722737cd67e9b057428b9c2fbb7821>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type RenameAccountInput = {
  accountId: string;
  expectedName: string;
  name: string;
};
export type RenameAccountMutation$variables = {
  input: RenameAccountInput;
};
export type RenameAccountMutation$data = {
  readonly renameAccount: {
    readonly __typename: "RenameAccountSuccess";
    readonly result: {
      readonly id: string;
      readonly name: string;
    };
  } | {
    readonly __typename: "RenameAccountUserError";
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type RenameAccountMutation = {
  response: RenameAccountMutation$data;
  variables: RenameAccountMutation$variables;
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
    "name": "renameAccount",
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
            "concreteType": "Account",
            "kind": "LinkedField",
            "name": "result",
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
                "name": "name",
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "RenameAccountSuccess",
        "abstractKey": null
      },
      {
        "kind": "InlineFragment",
        "selections": [
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "message",
            "storageKey": null
          }
        ],
        "type": "RenameAccountUserError",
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
    "name": "RenameAccountMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "RenameAccountMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "4a86fb77089c0cc2f65d1b26938ea9ba",
    "id": null,
    "metadata": {},
    "name": "RenameAccountMutation",
    "operationKind": "mutation",
    "text": "mutation RenameAccountMutation(\n  $input: RenameAccountInput!\n) {\n  renameAccount(input: $input) {\n    __typename\n    ... on RenameAccountSuccess {\n      result {\n        id\n        name\n      }\n    }\n    ... on RenameAccountUserError {\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "5a9986f6902473a4f33b42952fd36e80";

export default node;
