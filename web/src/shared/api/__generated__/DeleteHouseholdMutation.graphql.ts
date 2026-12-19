/**
 * @generated SignedSource<<52115bcf260289a373e43536de7471ba>>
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
    readonly __typename: "DeleteHouseholdSuccess";
    readonly householdId: string;
  } | {
    readonly __typename: "DeleteHouseholdUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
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
        "type": "DeleteHouseholdUserError",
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
    "cacheID": "437fc77689f64651ffd656ac365cbc2f",
    "id": null,
    "metadata": {},
    "name": "DeleteHouseholdMutation",
    "operationKind": "mutation",
    "text": "mutation DeleteHouseholdMutation(\n  $input: DeleteHouseholdInput!\n) {\n  deleteHousehold(input: $input) {\n    __typename\n    ... on DeleteHouseholdSuccess {\n      householdId\n    }\n    ... on DeleteHouseholdUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "e9754c5cbb5ba1b03a6b3634da6a783e";

export default node;
