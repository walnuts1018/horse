import { z } from "zod";

import type { CorrectionPreview, CorrectionProposal } from "../api/correction-proposals";

import { canonicalRelayId } from "../../../shared/api";

const originalItems = z.object({
  items: z.array(
    z.object({ item_id: z.string(), name: z.string(), category_id: z.string().nullable() }),
  ),
});
const itemMetadataEdit = z.object({
  id: z.string(),
  name: z.string().optional(),
  categoryId: z.string().nullable().optional(),
});

const proposedItems = z.object({
  itemMetadataPatch: z.object({ items: z.array(itemMetadataEdit).min(1) }),
});

export type PurchaseItemMetadataEdit = z.infer<typeof itemMetadataEdit>;

const preparedItems = z.object({
  items: z.array(
    z.object({
      id: z.string(),
      value: z.object({ name: z.string(), categoryId: z.string().nullable() }),
    }),
  ),
});

const itemId = (id: string) => canonicalRelayId("PurchaseItem", id);
const categoryId = (id: string | null) => (id === null ? null : canonicalRelayId("Category", id));
const hasMetadata = (value: unknown) =>
  typeof value === "object" && value !== null && "itemMetadataPatch" in value;

export type PurchaseItemMetadataChange = {
  id: string;
  originalName: string;
  name?: { before: string; after: string };
  category?: { before: string | null; after: string | null };
};

function itemMetadataChanges(
  previous: unknown,
  changes: readonly PurchaseItemMetadataEdit[],
  preview?: { proposed: unknown },
): PurchaseItemMetadataChange[] | null {
  const originals = originalItems.safeParse(previous).data?.items;
  const prepared = preview ? preparedItems.safeParse(preview.proposed).data?.items : undefined;
  if (!originals || (preview && !prepared)) return null;

  const originalById = new Map(originals.map((item) => [itemId(item.item_id), item]));
  const preparedById = new Map(prepared?.map((item) => [itemId(item.id), item.value]));
  if (originalById.size !== originals.length || (prepared && preparedById.size !== prepared.length))
    return null;

  const result: PurchaseItemMetadataChange[] = [];
  for (const wanted of changes) {
    const id = itemId(wanted.id);
    const original = originalById.get(id);
    const approved = preparedById.get(id);
    if (!original || (preview && !approved)) return null;
    const name = wanted.name === undefined ? undefined : (approved?.name ?? wanted.name);
    const category =
      wanted.categoryId === undefined
        ? undefined
        : approved
          ? approved.categoryId
          : wanted.categoryId;
    const change: PurchaseItemMetadataChange = { id, originalName: original.name };
    if (name !== undefined && name !== original.name)
      change.name = { before: original.name, after: name };
    if (category !== undefined && categoryId(category) !== categoryId(original.category_id))
      change.category = { before: original.category_id, after: category };
    if (change.name || change.category) result.push(change);
  }
  return result.length > 0 ? result : null;
}

function requestedItems(proposal: unknown) {
  return proposedItems.safeParse(proposal).data?.itemMetadataPatch.items;
}

export function listedItemMetadata(
  previous: unknown,
  proposed: unknown,
): PurchaseItemMetadataChange[] | null | undefined {
  if (!hasMetadata(proposed)) return undefined;
  const edits = requestedItems(proposed);
  return edits ? itemMetadataChanges(previous, edits) : null;
}

export function previewItemMetadataChanges(
  preview: Pick<CorrectionPreview["changes"][number], "previous" | "proposed">,
  edits: readonly PurchaseItemMetadataEdit[],
) {
  return itemMetadataChanges(preview.previous, edits, { proposed: preview.proposed });
}

export function previewedItemMetadata(
  impact: CorrectionPreview | undefined,
  rows: readonly CorrectionProposal[],
) {
  const result = new Map<string, PurchaseItemMetadataChange[] | null>();
  if (!impact) return result;
  for (const row of rows) {
    if (!hasMetadata(row.proposed)) continue;
    const change = impact.changes.find(
      ({ purchase_id, proposal_ids }) =>
        purchase_id === row.purchase_id && proposal_ids.length === 1 && proposal_ids[0] === row.id,
    );
    const edits = requestedItems(row.proposed);
    result.set(row.id, change && edits ? previewItemMetadataChanges(change, edits) : null);
  }
  return result;
}
