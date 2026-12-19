/**
 * @generated SignedSource<<2588520fd3d09118a02440ad43f8159b>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type SetMemberAllocationDefaultsInput = {
  allocations: ReadonlyArray<MemberAllocationInput>;
  effectiveFrom: string;
  householdId: string;
};
export type MemberAllocationInput = {
  memberId: string;
  weight: number;
};
export type SetMemberAllocationDefaultsMutation$variables = {
  input: SetMemberAllocationDefaultsInput;
};
export type SetMemberAllocationDefaultsMutation$data = {
  readonly setMemberAllocationDefaults: {
    readonly __typename: string;
    readonly code?: MutationErrorCode;
    readonly effectiveFrom?: string;
    readonly message?: string;
  };
};
export type SetMemberAllocationDefaultsMutation = {
  response: SetMemberAllocationDefaultsMutation$data;
  variables: SetMemberAllocationDefaultsMutation$variables;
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
    "name": "setMemberAllocationDefaults",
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
            "name": "effectiveFrom",
            "storageKey": null
          }
        ],
        "type": "SetMemberAllocationDefaultsSuccess",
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
    "name": "SetMemberAllocationDefaultsMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "SetMemberAllocationDefaultsMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "7cd80f8dd14837837e0bcf794f084317",
    "id": null,
    "metadata": {},
    "name": "SetMemberAllocationDefaultsMutation",
    "operationKind": "mutation",
    "text": "mutation SetMemberAllocationDefaultsMutation(\n  $input: SetMemberAllocationDefaultsInput!\n) {\n  setMemberAllocationDefaults(input: $input) {\n    __typename\n    ... on SetMemberAllocationDefaultsSuccess {\n      effectiveFrom\n    }\n    ... on MutationError {\n      __isMutationError: __typename\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "d7950fb53c975c2d06ac207477b2f7c0";

export default node;
