/**
 * @generated SignedSource<<c435216fdd996e405f4cbd2e7ac1bb52>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MemberAllocationDefaultsQuery$variables = {
  asOf: string;
  householdId: string;
};
export type MemberAllocationDefaultsQuery$data = {
  readonly memberAllocationDefaults: ReadonlyArray<{
    readonly memberId: string;
    readonly weight: number;
  }>;
};
export type MemberAllocationDefaultsQuery = {
  response: MemberAllocationDefaultsQuery$data;
  variables: MemberAllocationDefaultsQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "asOf"
},
v1 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "householdId"
},
v2 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "asOf",
        "variableName": "asOf"
      },
      {
        "kind": "Variable",
        "name": "householdId",
        "variableName": "householdId"
      }
    ],
    "concreteType": "MemberAllocationEntry",
    "kind": "LinkedField",
    "name": "memberAllocationDefaults",
    "plural": true,
    "selections": [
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
        "name": "weight",
        "storageKey": null
      }
    ],
    "storageKey": null
  }
];
return {
  "fragment": {
    "argumentDefinitions": [
      (v0/*:: as any*/),
      (v1/*:: as any*/)
    ],
    "kind": "Fragment",
    "metadata": null,
    "name": "MemberAllocationDefaultsQuery",
    "selections": (v2/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": [
      (v1/*:: as any*/),
      (v0/*:: as any*/)
    ],
    "kind": "Operation",
    "name": "MemberAllocationDefaultsQuery",
    "selections": (v2/*:: as any*/)
  },
  "params": {
    "cacheID": "9b3384af633a57fe8678f420761959b1",
    "id": null,
    "metadata": {},
    "name": "MemberAllocationDefaultsQuery",
    "operationKind": "query",
    "text": "query MemberAllocationDefaultsQuery(\n  $householdId: ID!\n  $asOf: Date!\n) {\n  memberAllocationDefaults(householdId: $householdId, asOf: $asOf) {\n    memberId\n    weight\n  }\n}\n"
  }
};
})();

(node as any).hash = "cf285e8bb30bbc49330441185e6f354e";

export default node;
