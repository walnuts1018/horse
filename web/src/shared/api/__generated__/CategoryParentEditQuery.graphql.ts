/**
 * @generated SignedSource<<0d82910fb8413d1967927dd5e074e1bb>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type CategoryParentEditQuery$variables = {
  categoryId: string;
  householdId: string;
};
export type CategoryParentEditQuery$data = {
  readonly categoryParentEdit: {
    readonly categoryId: string;
    readonly parentId: string | null | undefined;
    readonly revision: number;
  } | null | undefined;
};
export type CategoryParentEditQuery = {
  response: CategoryParentEditQuery$data;
  variables: CategoryParentEditQuery$variables;
};

const node: ConcreteRequest = (function(){
var v0 = {
  "defaultValue": null,
  "kind": "LocalArgument",
  "name": "categoryId"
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
        "name": "categoryId",
        "variableName": "categoryId"
      },
      {
        "kind": "Variable",
        "name": "householdId",
        "variableName": "householdId"
      }
    ],
    "concreteType": "CategoryParentEdit",
    "kind": "LinkedField",
    "name": "categoryParentEdit",
    "plural": false,
    "selections": [
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "categoryId",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "parentId",
        "storageKey": null
      },
      {
        "alias": null,
        "args": null,
        "kind": "ScalarField",
        "name": "revision",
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
    "name": "CategoryParentEditQuery",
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
    "name": "CategoryParentEditQuery",
    "selections": (v2/*:: as any*/)
  },
  "params": {
    "cacheID": "a7098a50970c0524ec73172164ed6a79",
    "id": null,
    "metadata": {},
    "name": "CategoryParentEditQuery",
    "operationKind": "query",
    "text": "query CategoryParentEditQuery(\n  $householdId: ID!\n  $categoryId: ID!\n) {\n  categoryParentEdit(householdId: $householdId, categoryId: $categoryId) {\n    categoryId\n    parentId\n    revision\n  }\n}\n"
  }
};
})();

(node as any).hash = "6a30bd7527198b6c9cfde50e05be9f05";

export default node;
