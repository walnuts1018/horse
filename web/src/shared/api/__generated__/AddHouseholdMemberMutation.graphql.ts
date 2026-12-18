/**
 * @generated SignedSource<<416a9a1af0505ae89019aaee93ef1758>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type AddHouseholdMemberInput = {
  displayName: string;
  householdId: string;
};
export type AddHouseholdMemberMutation$variables = {
  input: AddHouseholdMemberInput;
};
export type AddHouseholdMemberMutation$data = {
  readonly addHouseholdMember: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly displayName?: string;
    readonly householdId?: string;
    readonly memberId?: string;
    readonly message?: string;
  };
};
export type AddHouseholdMemberMutation = {
  response: AddHouseholdMemberMutation$data;
  variables: AddHouseholdMemberMutation$variables;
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
    "name": "addHouseholdMember",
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
            "name": "memberId",
            "storageKey": null
          },
          {
            "alias": null,
            "args": null,
            "kind": "ScalarField",
            "name": "displayName",
            "storageKey": null
          }
        ],
        "type": "AddHouseholdMemberSuccess",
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
    "name": "AddHouseholdMemberMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "AddHouseholdMemberMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "7cbbbfad24f6392d86fee8c1147fa935",
    "id": null,
    "metadata": {},
    "name": "AddHouseholdMemberMutation",
    "operationKind": "mutation",
    "text": "mutation AddHouseholdMemberMutation(\n  $input: AddHouseholdMemberInput!\n) {\n  addHouseholdMember(input: $input) {\n    __typename\n    ... on AddHouseholdMemberSuccess {\n      householdId\n      memberId\n      displayName\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "08bb774e2e4f98fccbb4a8a55bed71af";

export default node;
