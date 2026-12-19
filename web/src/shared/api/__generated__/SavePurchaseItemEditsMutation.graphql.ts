/**
 * @generated SignedSource<<5fbfa4aaed9ed72265f0ebcb89445c21>>
 * @lightSyntaxTransform
 */

/* tslint:disable */
/* eslint-disable */
// @ts-nocheck

import type { ConcreteRequest } from 'relay-runtime';
export type MutationErrorCode = "BAD_INPUT" | "CONFLICT" | "NOT_FOUND" | "%future added value";
export type PurchaseDatePrecision = "DATE_ONLY" | "DATE_TIME" | "%future added value";
export type SavePurchaseItemEditsInput = {
  items: ReadonlyArray<UpdatePurchaseItemInput>;
  purchaseBaseRevision: number;
  purchaseId: string;
  purchasePatch?: PurchasePatch | null | undefined;
};
export type PurchasePatch = {
  datePrecision?: PurchaseDatePrecision | null | undefined;
  merchant?: string | null | undefined;
  occurredAt?: string | null | undefined;
  paymentAllocations?: ReadonlyArray<UpdatePurchasePaymentInput> | null | undefined;
};
export type UpdatePurchasePaymentInput = {
  amountYen: number;
  paymentAccountId: string;
};
export type UpdatePurchaseItemInput = {
  allocations?: ReadonlyArray<UpdatePurchaseItemAllocationInput> | null | undefined;
  amountYen?: number | null | undefined;
  baseRevision: number;
  categoryId?: string | null | undefined;
  itemId: string;
  name?: string | null | undefined;
  printedUnitPrice?: UpdatePurchaseItemPrintedUnitPriceInput | null | undefined;
  productLearning?: ProductLearningConfigurationInput | null | undefined;
  productVariantId?: string | null | undefined;
  quantity?: UpdatePurchaseItemQuantityInput | null | undefined;
};
export type UpdatePurchaseItemQuantityInput = {
  denominator: string;
  numerator: string;
  unit: string;
};
export type UpdatePurchaseItemPrintedUnitPriceInput = {
  amountYen: number;
  basis: UpdatePurchaseItemQuantityInput;
};
export type ProductLearningConfigurationInput = {
  itemOnly: boolean;
  merchantAlias?: never;
  variantName?: never;
} | {
  itemOnly?: never;
  merchantAlias?: never;
  variantName: string;
} | {
  itemOnly?: never;
  merchantAlias: boolean;
  variantName?: never;
};
export type UpdatePurchaseItemAllocationInput = {
  poolId: string;
  weight: number;
};
export type SavePurchaseItemEditsMutation$variables = {
  input: SavePurchaseItemEditsInput;
};
export type SavePurchaseItemEditsMutation$data = {
  readonly savePurchaseItemEdits: {
    readonly __typename: "SavePurchaseItemEditsSuccess";
    readonly items: ReadonlyArray<{
      readonly allocations: ReadonlyArray<{
        readonly amountYen: number;
        readonly poolId: string;
        readonly poolName: string;
        readonly weight: number;
      }>;
      readonly amountYen: number;
      readonly categoryId: string | null | undefined;
      readonly currency: string;
      readonly effectiveUnitPrice: {
        readonly denominatorYen: string;
        readonly numeratorYen: string;
      } | null | undefined;
      readonly id: string;
      readonly memberAllocations: ReadonlyArray<{
        readonly amountYen: number;
        readonly memberId: string;
        readonly weight: number;
      }>;
      readonly name: string;
      readonly printedUnitPrice: {
        readonly amountYen: number;
        readonly basis: {
          readonly denominator: string;
          readonly numerator: string;
          readonly unit: string;
        };
      } | null | undefined;
      readonly productVariantId: string | null | undefined;
      readonly quantity: {
        readonly denominator: string;
        readonly numerator: string;
        readonly unit: string;
      } | null | undefined;
      readonly remainingRefundableAmountYen: number;
      readonly revision: number;
      readonly tags: ReadonlyArray<{
        readonly archived: boolean;
        readonly householdId: string;
        readonly id: string;
        readonly name: string;
        readonly revision: number;
      }>;
    }>;
  } | {
    readonly __typename: "SavePurchaseItemEditsUserError";
    readonly code: MutationErrorCode;
    readonly message: string;
  } | {
    // This will never be '%other', but we need some
    // value in case none of the concrete values match.
    readonly __typename: "%other";
  };
};
export type SavePurchaseItemEditsMutation = {
  response: SavePurchaseItemEditsMutation$data;
  variables: SavePurchaseItemEditsMutation$variables;
};

const node: ConcreteRequest = (function(){
var v0 = [
  {
    "defaultValue": null,
    "kind": "LocalArgument",
    "name": "input"
  }
],
v1 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "id",
  "storageKey": null
},
v2 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "name",
  "storageKey": null
},
v3 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "amountYen",
  "storageKey": null
},
v4 = [
  {
    "alias": null,
    "args": null,
    "kind": "ScalarField",
    "name": "numerator",
    "storageKey": null
  },
  {
    "alias": null,
    "args": null,
    "kind": "ScalarField",
    "name": "denominator",
    "storageKey": null
  },
  {
    "alias": null,
    "args": null,
    "kind": "ScalarField",
    "name": "unit",
    "storageKey": null
  }
],
v5 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "revision",
  "storageKey": null
},
v6 = {
  "alias": null,
  "args": null,
  "kind": "ScalarField",
  "name": "weight",
  "storageKey": null
},
v7 = [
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
    "name": "savePurchaseItemEdits",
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
            "concreteType": "PurchaseItem",
            "kind": "LinkedField",
            "name": "items",
            "plural": true,
            "selections": [
              (v1/*:: as any*/),
              (v2/*:: as any*/),
              (v3/*:: as any*/),
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "remainingRefundableAmountYen",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "kind": "ScalarField",
                "name": "currency",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "PurchaseQuantity",
                "kind": "LinkedField",
                "name": "quantity",
                "plural": false,
                "selections": (v4/*:: as any*/),
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "PrintedUnitPrice",
                "kind": "LinkedField",
                "name": "printedUnitPrice",
                "plural": false,
                "selections": [
                  (v3/*:: as any*/),
                  {
                    "alias": null,
                    "args": null,
                    "concreteType": "PurchaseQuantity",
                    "kind": "LinkedField",
                    "name": "basis",
                    "plural": false,
                    "selections": (v4/*:: as any*/),
                    "storageKey": null
                  }
                ],
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "EffectiveUnitPrice",
                "kind": "LinkedField",
                "name": "effectiveUnitPrice",
                "plural": false,
                "selections": [
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "numeratorYen",
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "denominatorYen",
                    "storageKey": null
                  }
                ],
                "storageKey": null
              },
              (v5/*:: as any*/),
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
                "name": "productVariantId",
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "MemberPurchaseAllocation",
                "kind": "LinkedField",
                "name": "memberAllocations",
                "plural": true,
                "selections": [
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "memberId",
                    "storageKey": null
                  },
                  (v6/*:: as any*/),
                  (v3/*:: as any*/)
                ],
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "PurchaseItemAllocation",
                "kind": "LinkedField",
                "name": "allocations",
                "plural": true,
                "selections": [
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "poolId",
                    "storageKey": null
                  },
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "poolName",
                    "storageKey": null
                  },
                  (v6/*:: as any*/),
                  (v3/*:: as any*/)
                ],
                "storageKey": null
              },
              {
                "alias": null,
                "args": null,
                "concreteType": "Tag",
                "kind": "LinkedField",
                "name": "tags",
                "plural": true,
                "selections": [
                  (v1/*:: as any*/),
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "householdId",
                    "storageKey": null
                  },
                  (v2/*:: as any*/),
                  {
                    "alias": null,
                    "args": null,
                    "kind": "ScalarField",
                    "name": "archived",
                    "storageKey": null
                  },
                  (v5/*:: as any*/)
                ],
                "storageKey": null
              }
            ],
            "storageKey": null
          }
        ],
        "type": "SavePurchaseItemEditsSuccess",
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
        "type": "SavePurchaseItemEditsUserError",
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
    "name": "SavePurchaseItemEditsMutation",
    "selections": (v7/*:: as any*/),
    "type": "Mutation",
    "abstractKey": null
  },
  "kind": "Request",
  "operation": {
    "argumentDefinitions": (v0/*:: as any*/),
    "kind": "Operation",
    "name": "SavePurchaseItemEditsMutation",
    "selections": (v7/*:: as any*/)
  },
  "params": {
    "cacheID": "698890a44f03bf0556922b35a932e250",
    "id": null,
    "metadata": {},
    "name": "SavePurchaseItemEditsMutation",
    "operationKind": "mutation",
    "text": "mutation SavePurchaseItemEditsMutation(\n  $input: SavePurchaseItemEditsInput!\n) {\n  savePurchaseItemEdits(input: $input) {\n    __typename\n    ... on SavePurchaseItemEditsSuccess {\n      items {\n        id\n        name\n        amountYen\n        remainingRefundableAmountYen\n        currency\n        quantity {\n          numerator\n          denominator\n          unit\n        }\n        printedUnitPrice {\n          amountYen\n          basis {\n            numerator\n            denominator\n            unit\n          }\n        }\n        effectiveUnitPrice {\n          numeratorYen\n          denominatorYen\n        }\n        revision\n        categoryId\n        productVariantId\n        memberAllocations {\n          memberId\n          weight\n          amountYen\n        }\n        allocations {\n          poolId\n          poolName\n          weight\n          amountYen\n        }\n        tags {\n          id\n          householdId\n          name\n          archived\n          revision\n        }\n      }\n    }\n    ... on SavePurchaseItemEditsUserError {\n      code\n      message\n    }\n  }\n}\n"
  }
};
})();

(node as any).hash = "b2870cc27e9937df77a239d0768cc832";

export default node;
