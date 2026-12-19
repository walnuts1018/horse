/**
 * @generated SignedSource<<ca9811d527a64f02d87787e1183d7402>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type DeleteHouseholdInput = {
  householdId: string;
};
export type DeleteHouseholdMutation$variables = {
  input: DeleteHouseholdInput;
};
export type DeleteHouseholdMutation$data = {
  readonly deleteHousehold: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly householdId?: string;
    readonly message?: string;
  };
};
export type DeleteHouseholdMutation = {
  response: DeleteHouseholdMutation$data;
  variables: DeleteHouseholdMutation$variables;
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
    "name": "deleteHousehold",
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
          }
        ],
        "type": "DeleteHouseholdSuccess",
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
    "name": "DeleteHouseholdMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "DeleteHouseholdMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "0f94238707ab0089ae8a6b761033148e",
    "id": null,
    "metadata": {},
    "name": "DeleteHouseholdMutation",
    "operationKind": "mutation",
    "text": "mutation DeleteHouseholdMutation(\n  $input: DeleteHouseholdInput!\n) {\n  deleteHousehold(input: $input) {\n    __typename\n    ... on DeleteHouseholdSuccess {\n      householdId\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "74c1a77fe845a8d9fdc27229043b2105";

export default node;
