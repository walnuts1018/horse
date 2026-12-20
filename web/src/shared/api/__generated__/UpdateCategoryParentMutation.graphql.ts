/**
 * @generated SignedSource<<a236ac13990ba6b6d03f540b749c038d>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type UpdateCategoryParentInput = {
  categoryId: string;
  expectedRevision: number;
  householdId: string;
  parentId?: string | null | undefined;
};
export type UpdateCategoryParentMutation$variables = {
  input: UpdateCategoryParentInput;
};
export type UpdateCategoryParentMutation$data = {
  readonly updateCategoryParent: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly message?: string;
    readonly result?: {
      readonly categoryId: string;
      readonly parentId: string | null | undefined;
      readonly revision: number;
    };
  };
};
export type UpdateCategoryParentMutation = {
  response: UpdateCategoryParentMutation$data;
  variables: UpdateCategoryParentMutation$variables;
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
    "name": "updateCategoryParent",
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
            "concreteType": "CategoryParentEdit",
            "kind": "LinkedField",
            "name": "result",
            "plural": false,
            "selections": [
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "categoryId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "parentId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "revision",
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "UpdateCategoryParentSuccess",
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
        "type": "MutationError",
        "abstractKey": "__isMutationError"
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
    "name": "UpdateCategoryParentMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "UpdateCategoryParentMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "90d478af0d672660931eaf20ccff3a8b",
    "id": null,
    "metadata": {},
    "name": "UpdateCategoryParentMutation",
    "operationKind": "mutation",
    "text": "mutation UpdateCategoryParentMutation(\n  $input: UpdateCategoryParentInput!\n) {\n  updateCategoryParent(input: $input) {\n    __typename\n    ... on UpdateCategoryParentSuccess {\n      result {\n        categoryId\n        parentId\n        revision\n      }\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "d29cc4f4520d6d0a18141d56bb3077cc";

export default node;
