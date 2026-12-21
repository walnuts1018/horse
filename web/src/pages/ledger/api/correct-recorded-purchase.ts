import { graphql } from "react-relay";
import { z } from "zod";

import type { PurchaseItemMetadataEdit } from "../../../entities/purchase";

import {
  commitGraphQLMutation,
  MutationUserError,
  type CorrectRecordedPurchaseMutation,
} from "../../../shared/api";

const correctRecordedPurchaseMutation = graphql`
  mutation CorrectRecordedPurchaseMutation($input: CorrectRecordedPurchaseInput!) {
    correctRecordedPurchase(input: $input) {
      __typename
      ... on CreatePurchaseSuccess {
        result {
          id
          revision
        }
      }
      ... on CreatePurchaseUserError {
        code
        message
      }
    }
  }
`;

export type CorrectRecordedPurchaseInput = CorrectRecordedPurchaseMutation["variables"]["input"];

export function correctRecordedPurchase(input: CorrectRecordedPurchaseInput) {
  return commitGraphQLMutation<CorrectRecordedPurchaseMutation, void>(
    correctRecordedPurchaseMutation,
    { input },
    ({ correctRecordedPurchase: result }) => {
      if (result.__typename === "CreatePurchaseUserError") {
        throw new MutationUserError(result.message, result.code);
      }
      if (
        result.__typename !== "CreatePurchaseSuccess" ||
        result.result.id !== input.purchaseId ||
        result.result.revision <= input.expectedRevision
      ) {
        throw new Error("訂正結果を取得できませんでした。");
      }
    },
  );
}

const measure = z.object({
  numerator: z.number().int(),
  denominator: z.number().int(),
  unit: z.string(),
});

const printedUnitPrice = z.object({
  amount_yen: z.number().int(),
  basis: measure,
});

export type RecordedMeasure = z.infer<typeof measure>;
export type RecordedUnitPrice = z.infer<typeof printedUnitPrice>;

const editableBaseline = z.object({
  timeOnly: z.boolean().optional(),
  canCancelItems: z.boolean().optional(),
  merchant: z.string(),
  occurredAt: z.string(),
  datePrecision: z.enum(["DATE_ONLY", "DATE_TIME"]),
  items: z.array(
    z.object({
      id: z.string(),
      name: z.string(),
      cancelled: z.boolean().optional(),
      categoryId: z.string().nullable(),
      amountYen: z.number().int(),
      quantity: measure.nullish(),
      printedUnitPrice: printedUnitPrice.nullish(),
      memberAllocations: z.array(
        z.object({ memberId: z.string(), weight: z.number().int(), amountYen: z.number().int() }),
      ),
    }),
  ),
});

const baseline = z.object({
  editable: editableBaseline.nullish(),
  revision: z.number().int(),
  totalYen: z.number().int(),
  payer: z.discriminatedUnion("kind", [
    z.object({ kind: z.literal("MEMBER"), memberId: z.string() }),
    z.object({ kind: z.literal("SHARED") }),
    z.object({ kind: z.literal("UNKNOWN") }),
  ]),
  memberAmounts: z.array(z.object({ memberId: z.string(), amountYen: z.number().int() })),
});

export async function readRecordedPurchaseBaseline(purchaseId: string, signal: AbortSignal) {
  const response = await fetch(`/purchases/${encodeURIComponent(purchaseId)}/correction-baseline`, {
    credentials: "include",
    cache: "no-store",
    signal,
  });
  if (!response.ok) throw new Error("現在の会計を取得できませんでした。");
  return baseline.parse(await response.json());
}

export type EditableCorrectionBaseline = z.infer<typeof editableBaseline>;

type DetailItemPatch = {
  id: string;
  name?: string;
  categoryId?: string | null;
  amountYen?: number;
  memberAllocations?: Array<{ memberId: string; weight: number }>;
};

type ItemReplacement = {
  item_id?: string;
  name: string;
  category_id: string | null;
  amount_yen: number;
  quantity?: RecordedMeasure | null;
  printed_unit_price?: RecordedUnitPrice | null;
  member_allocations: Array<{ member_id: string; weight: number }>;
};

export type RecordedItemReplacement = {
  merchant?: string;
  occurred_on?: string;
  occurred_at?: string;
  payer: { kind: "shared" } | { kind: "member"; member_id: string };
  items: ItemReplacement[];
};

export type ItemMetadataDraft = PurchaseItemMetadataEdit;

export type CorrectionDetailPatch = {
  itemMetadata?: ItemMetadataDraft[];
  cancelItemId?: string;
  itemReplacement?: RecordedItemReplacement;
  merchant?: string;
  occurredOn?: string;
  occurredAt?: string;
  payer?: { kind: "SHARED" } | { kind: "MEMBER"; memberId: string };
  items?: DetailItemPatch[];
  allMemberAllocations?: Array<{ memberId: string; weight: number }>;
};

export async function createCorrectionDraft(
  purchaseId: string,
  input: {
    expectedRevision: number;
    idempotencyKey: string;
    reason: string;
    patch: CorrectionDetailPatch | { cancel: true };
  },
) {
  const response = await fetch(`/purchases/${encodeURIComponent(purchaseId)}/correction-draft`, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(
      "itemReplacement" in input.patch
        ? { ...input, patch: {}, itemReplacement: input.patch.itemReplacement }
        : input,
    ),
  });
  if (response.status === 409 || response.status === 400) {
    const failure = z
      .object({ error: z.string() })
      .safeParse(await response.json().catch(() => null));
    throw new Error(
      failure.success ? failure.data.error : "会計を開き直し、訂正する項目を確認してください。",
    );
  }
  if (response.status === 422) {
    throw new Error("締め済みの期間、統合済みの会計、または旧方式の記録は取り消せません。");
  }
  if (!response.ok) throw new Error("訂正内容を確認できませんでした。");
  return z.object({ proposalId: z.string() }).parse(await response.json());
}

const draftBatch = z.object({
  proposals: z.array(z.object({ purchase_id: z.string(), proposal_id: z.string() })),
});
const draftBatchError = z.object({
  error: z.string(),
  correctionIndex: z.number().int().nullable(),
});

export type DraftFieldCorrection = {
  purchaseId: string;
  expectedRevision: number;
  patch: CorrectionDetailPatch;
};

export async function createCorrectionBatchDraft(input: {
  householdId: string;
  reason: string;
  idempotencyKey: string;
  corrections: DraftFieldCorrection[];
}) {
  const response = await fetch("/purchases/correction-proposals/draft-fields", {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  const payload: unknown = await response.json().catch(() => null);
  if (response.status === 413)
    throw new Error("訂正内容のデータ量が多すぎます。会計を分けてください。");
  if (!response.ok) {
    const failure = draftBatchError.safeParse(payload).data;
    if (failure) return { kind: "error" as const, ...failure, conflict: response.status === 409 };
    throw new Error("訂正内容を確認できませんでした。");
  }
  return { kind: "prepared" as const, proposals: draftBatch.parse(payload).proposals };
}
