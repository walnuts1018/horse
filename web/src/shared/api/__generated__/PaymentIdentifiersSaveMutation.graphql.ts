/**
 * @generated SignedSource<<b44c2b003b268ee1b7e1f7c81b5386fd>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type PaymentIdentifierPayer = "MEMBER" | "SHARED" | "UNKNOWN" | "%future added value";
export type SavePaymentIdentifierInput = {
  householdId: string;
  id?: string | null | undefined;
  label: string;
  memberId?: string | null | undefined;
  payer: PaymentIdentifierPayer;
  usedByMemberId?: string | null | undefined;
};
export type PaymentIdentifiersSaveMutation$variables = {
  input: SavePaymentIdentifierInput;
};
export type PaymentIdentifiersSaveMutation$data = {
  readonly savePaymentIdentifier: {
    readonly id: string;
    readonly label: string;
    readonly memberId: string | null | undefined;
    readonly payer: PaymentIdentifierPayer;
    readonly usedByMemberId: string | null | undefined;
  };
};
export type PaymentIdentifiersSaveMutation = {
  response: PaymentIdentifiersSaveMutation$data;
  variables: PaymentIdentifiersSaveMutation$variables;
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
    "concreteType": "PaymentIdentifierSetting",
    "kind": "LinkedField",
    "name": "savePaymentIdentifier",
    "plural": false,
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
    "name": "PaymentIdentifiersSaveMutation",
    "selections": (v1/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "PaymentIdentifiersSaveMutation",
    "selections": (v1/*:: as any*/)
  },
  "params": {
    "cacheID": "c5ed321f86bd00540023408668d80c64",
    "id": null,
    "metadata": {},
    "name": "PaymentIdentifiersSaveMutation",
    "operationKind": "mutation",
    "text": "mutation PaymentIdentifiersSaveMutation(\n  $input: SavePaymentIdentifierInput!\n) {\n  savePaymentIdentifier(input: $input) {\n    id\n    label\n    payer\n    memberId\n    usedByMemberId\n  }\n}\n"
  }
};
})();

(node as any).hash = "c2923713e1915f979e3f1133649908f2";

export default node;
