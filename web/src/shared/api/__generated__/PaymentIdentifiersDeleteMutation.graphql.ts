/**
 * @generated SignedSource<<2225f0f8f0e6911ea97700fdbd8c7ff7>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type PaymentIdentifiersDeleteMutation$variables = {
  householdId: string;
  id: string;
};
export type PaymentIdentifiersDeleteMutation$data = {
  readonly deletePaymentIdentifier: boolean;
};
export type PaymentIdentifiersDeleteMutation = {
  response: PaymentIdentifiersDeleteMutation$data;
  variables: PaymentIdentifiersDeleteMutation$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "householdId"
  },
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "id"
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
      },
      {
        "kind": "Variable",
        "name": "id",
        "variableName": "id"
      }
    ],
    "kind": "ScalarField",
    "name": "deletePaymentIdentifier",
    "storageKey": null
  }
];
return {
  "fragment": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Fragment",
    "metadata": null,
    "name": "PaymentIdentifiersDeleteMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "PaymentIdentifiersDeleteMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "c86ea18d0cb985473a60a854025f0e63",
    "id": null,
    "metadata": {},
    "name": "PaymentIdentifiersDeleteMutation",
    "operationKind": "mutation",
    "text": "mutation PaymentIdentifiersDeleteMutation(\n  $householdId: ID!\n  $id: ID!\n) {\n  deletePaymentIdentifier(householdId: $householdId, id: $id)\n}\n"
  }
};
})();

(node as any).hash = "4d1d472b4b934922dfff84151c988f2c";

export default node;
