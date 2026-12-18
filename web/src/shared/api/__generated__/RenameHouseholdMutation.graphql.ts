/**
 * @generated SignedSource<<c82fe1c2db99d1f713224bf58f4affbf>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type RenameHouseholdInput = {
  householdId: string;
  name: string;
};
export type RenameHouseholdMutation$variables = {
  input: RenameHouseholdInput;
};
export type RenameHouseholdMutation$data = {
  readonly renameHousehold: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly householdId?: string;
    readonly message?: string;
    readonly name?: string;
  };
};
export type RenameHouseholdMutation = {
  response: RenameHouseholdMutation$data;
  variables: RenameHouseholdMutation$variables;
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
    "name": "renameHousehold",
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
            "name": "householdId",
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
        "type": "RenameHouseholdSuccess",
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
    "name": "RenameHouseholdMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "RenameHouseholdMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "8616ef360f2fffd2f3d389e38e35282e",
    "id": null,
    "metadata": {},
    "name": "RenameHouseholdMutation",
    "operationKind": "mutation",
    "text": "mutation RenameHouseholdMutation(\n  $input: RenameHouseholdInput!\n) {\n  renameHousehold(input: $input) {\n    __typename\n    ... on RenameHouseholdSuccess {\n      householdId\n      name\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "048b276aad278cdb7a45dfbbdf86461d";

export default node;
