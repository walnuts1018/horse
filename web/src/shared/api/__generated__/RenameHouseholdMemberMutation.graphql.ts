/**
 * @generated SignedSource<<758390fd4bd4f3e416796089236cf924>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type RenameHouseholdMemberInput = {
  displayName: string;
  householdId: string;
};
export type RenameHouseholdMemberMutation$variables = {
  input: RenameHouseholdMemberInput;
};
export type RenameHouseholdMemberMutation$data = {
  readonly renameHouseholdMember: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly displayName?: string;
    readonly householdId?: string;
    readonly memberId?: string;
    readonly message?: string;
  };
};
export type RenameHouseholdMemberMutation = {
  response: RenameHouseholdMemberMutation$data;
  variables: RenameHouseholdMemberMutation$variables;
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
    "name": "renameHouseholdMember",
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
        "type": "RenameHouseholdMemberSuccess",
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
    "name": "RenameHouseholdMemberMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "RenameHouseholdMemberMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "031caa37d71942d11f681a3006072844",
    "id": null,
    "metadata": {},
    "name": "RenameHouseholdMemberMutation",
    "operationKind": "mutation",
    "text": "mutation RenameHouseholdMemberMutation(\n  $input: RenameHouseholdMemberInput!\n) {\n  renameHouseholdMember(input: $input) {\n    __typename\n    ... on RenameHouseholdMemberSuccess {\n      householdId\n      memberId\n      displayName\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "0b637387bb98ac62c69e41d82d430c26";

export default node;
