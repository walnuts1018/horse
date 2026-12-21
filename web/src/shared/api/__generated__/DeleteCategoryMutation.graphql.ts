/**
 * @generated SignedSource<<85258d384ed1087f641e59b8b6fb8ca6>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type DeleteCategoryInput = {
  categoryId: string;
};
export type DeleteCategoryMutation$variables = {
  input: DeleteCategoryInput;
};
export type DeleteCategoryMutation$data = {
  readonly deleteCategory: {
    readonly __typename: "DeleteCategoryUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type DeleteCategoryMutation = {
  response: DeleteCategoryMutation$data;
  variables: DeleteCategoryMutation$variables;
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
    "name": "deleteCategory",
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
        "type": "DeleteCategoryUserError",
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
    "name": "DeleteCategoryMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "DeleteCategoryMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "553c4719bcb8efaabecfb493906bfca0",
    "id": null,
    "metadata": {},
    "name": "DeleteCategoryMutation",
    "operationKind": "mutation",
    "text": "mutation DeleteCategoryMutation(\n  $input: DeleteCategoryInput!\n) {\n  deleteCategory(input: $input) {\n    __typename\n    ... on DeleteCategoryUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "233daae7efc8b3d991dec15d734f9eda";

export default node;
