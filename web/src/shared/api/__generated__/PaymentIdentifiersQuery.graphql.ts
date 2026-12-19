/**
 * @generated SignedSource<<7d50672cbacc182b41cd595b27d1838b>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type PaymentIdentifierPayer = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type PaymentIdentifiersQuery$variables = {
  householdId: string;
};
export type PaymentIdentifiersQuery$data = {
  readonly paymentIdentifiers: ReadonlyArray<{
    readonly id: string;
    readonly label: string;
    readonly memberId: string | null | undefined;
    readonly payer: PaymentIdentifierPayer;
    readonly usedByMemberId: string | null | undefined;
  }>;
};
export type PaymentIdentifiersQuery = {
  response: PaymentIdentifiersQuery$data;
  variables: PaymentIdentifiersQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "householdId"
  }
],
v1 = [
  {
    "alias": null,
    "args": [
      {
        "kind": "Variable",
        "name": "householdId",
        "variableName": "householdId"
      }
    ],
    "concreteType": "PaymentIdentifierSetting",
    "kind": "LinkedField",
    "name": "paymentIdentifiers",
    "plural": true,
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
        "name": "label",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "payer",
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
        "name": "usedByMemberId",
        "storageKey": null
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
    "name": "PaymentIdentifiersQuery",
    "selections": (v1/*:: as any*/),
    "type": "Query",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "PaymentIdentifiersQuery",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "014a90a84e15c0dae3215a0fc8121138",
    "id": null,
    "metadata": {},
    "name": "PaymentIdentifiersQuery",
    "operationKind": "query",
    "text": "query PaymentIdentifiersQuery(\n  $householdId: ID!\n) {\n  paymentIdentifiers(householdId: $householdId) {\n    id\n    label\n    payer\n    memberId\n    usedByMemberId\n  }\n}\n"
  }
};
})();

(node as any).hash = "c3c88eb412e16d49882975ee29a55aad";

export default node;
